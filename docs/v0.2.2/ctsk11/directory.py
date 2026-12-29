"""Isolated DIR3 migration and two-ledger probes. No user database opener."""
from contextlib import closing, contextmanager
from hashlib import sha256
from pathlib import Path
import json
import os
import re
import secrets
import sqlite3

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parents[2] / 'apps/desktop/electron/extensions/directoryStore.ts'
OLD = re.search(r'const schema=`([^`]+)`', SOURCE.read_text('utf8'))[1]
V2 = '2255051d01c3e9c9e6784eb667ff77d7d7eecb8a748d01f9ba738de875a2a004'
V3 = (HERE / 'dir3.sha256').read_text('ascii').strip()
LEGACY = ('directory', 'package_drafts', 'board_links', 'roots', 'versions', 'snapshots', 'grants', 'decisions')


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(',', ':'))


def digest(value):
    return sha256(encode(value).encode()).hexdigest()


def one(db, statement, args=()):
    return db.execute(statement, args).fetchone()[0]


def fingerprint(db):
    return digest([(t, n, k, sql.replace('\r\n', '\n') if sql else sql) for t, n, k, sql in db.execute(
        'SELECT type,name,tbl_name,sql FROM main.sqlite_schema ORDER BY type,name')])


def verify(db, version):
    expected = (0, 0, V2) if version == 2 else (0x44495233, 3, V3)
    require((one(db, 'PRAGMA application_id'), one(db, 'PRAGMA user_version'), fingerprint(db)) == expected,
            'directory schema')
    require(db.execute('PRAGMA integrity_check').fetchall() == [('ok',)], 'directory integrity')


def legacy_rows(db):
    return {t: db.execute(f'SELECT rowid,* FROM {t} ORDER BY rowid').fetchall() for t in LEGACY}


def migrate(db, fail=False):
    require(db.in_transaction and one(db, 'PRAGMA trusted_schema') == 0, 'exclusive transaction required')
    verify(db, 2)
    before = legacy_rows(db)
    stmt = ''
    for line in (HERE / 'dir3.sql').read_text('utf8').splitlines(True):
        stmt += line
        if sqlite3.complete_statement(stmt):
            db.execute(stmt)
            stmt = ''
            if fail and one(db, "SELECT count(*) FROM sqlite_schema WHERE name='dir3_instance'"):
                raise ValueError('interrupted')
    require(not stmt.strip() and before == legacy_rows(db), 'changed DIR2 rows')
    verify(db, 3)
    guards = {n for n, in db.execute("SELECT name FROM sqlite_schema WHERE type='trigger' AND name LIKE 'writer3_%'")}
    require(guards == {f'writer3_{t}_{a}' for t, in db.execute("SELECT name FROM sqlite_schema WHERE type='table'")
                       for a in ('INSERT', 'UPDATE', 'DELETE')}, 'incomplete DIR3 guards')


@contextmanager
def tx(db):
    db.execute('BEGIN IMMEDIATE')
    try:
        yield
        db.commit()
    finally:
        if db.in_transaction:
            db.rollback()


def fixture(db, owner, space, label, kind='skills', parent=None, version='1.0', access='read'):
    source = digest([space, 'source'])
    slot = digest([kind, parent and parent['slot'], label])
    key = digest([source, slot, parent and parent['key'], version])
    body = 'Example ' + label + ' v' + version
    pack = digest(body)
    epoch = next_epoch(db, owner, space)
    return dict(instance=digest([owner, 'fixture']), scope=digest([digest([owner]), space]),
                epoch=epoch, kind=kind, access=access, purpose='local_method',
                version=version, source=source, root=digest([source, 'root']), slot=slot, key=key, digest=pack,
                seal=digest([pack, body]), discovery=1, revision=epoch, generation=1, root_revision=1,
                parent=parent and parent['key'], parent_epoch=parent and parent['epoch'],
                parent_version=parent and parent['version'], parent_revision=parent and parent['revision']), body


def next_epoch(db, owner, space):
    return one(db, 'SELECT coalesce(max(epoch),0)+1 FROM directory_order WHERE owner_id=? AND space_id=?',
               (owner, space))


def order(db, owner, space, action, ref=None, prior=None, *, instance=None, identity='synthetic',
          seq=None, tag=None, before=None, after=None, cuts=None, operation=None):
    epoch = next_epoch(db, owner, space)
    scope = digest([tag or digest([owner]), space])
    head = db.execute('SELECT seq,result FROM directory_anchor WHERE owner_id=? AND space_id=?',
                      (owner, space)).fetchone() or (0, digest(0))
    if seq is None:
        seq = head[0]+1
    if before is None:
        before = head[1]
    if after is None:
        after = before if action == 'quarantine' else digest(epoch)
    if action == 'enable':
        row = db.execute('SELECT grant_key FROM directory_owned WHERE owner_id=? AND space_id=? AND slot=?',
                         (owner, space, ref['slot'])).fetchone()
        prior = row and row[0]
    if cuts is None:
        cuts = sorted(key for key, parent, source in db.execute(
            'SELECT grant_key,parent,source FROM directory_owned WHERE owner_id=? AND space_id=?', (owner, space))
            if action in ('off', 'quarantine') or (source == prior if action == 'remove' else
                                                  prior is not None and prior in (key, parent)))
    row = (owner, space, epoch, scope, instance or digest([owner, 'fixture']), identity,
           operation or secrets.token_hex(16), seq, before, after, action, prior, encode(cuts), ref and encode(ref))
    return (*row, digest(row))


def reserve(db, row):
    db.execute('INSERT INTO directory_order VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)', row)


def ack(db, row):
    # A normal readback cannot borrow the current epoch after a tightening.
    settle(db, row, 'applied', row[2], row[7], row[9])


def settle(db, row, state, fence, seq, result):
    db.execute('INSERT INTO directory_ack VALUES(?,?,?,?,?,?,?,?,?,?)',
               (*row[:3], row[6], row[-1], row[9], state, fence, seq, result))


def open_private(path):
    db = sqlite3.connect(path, isolation_level=None, timeout=0)
    db.executescript('PRAGMA trusted_schema=OFF; PRAGMA recursive_triggers=ON; PRAGMA foreign_keys=ON')
    return db


def physical(path):
    import stat
    for p in (path.parent.parent, path.parent, path, *(path.with_name(path.name+s)
                                                       for s in ('-journal', '-shm', '-wal'))):
        try:
            st = p.lstat()
        except FileNotFoundError:
            if p in (path.parent.parent, path.parent, path):
                raise
            continue
        require(not p.is_symlink() and not getattr(p, 'is_junction', lambda: False)()
                and not getattr(st, 'st_file_attributes', 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT, 'redirected')
        if p in (path.parent.parent, path.parent):
            require(stat.S_ISDIR(st.st_mode), 'invalid parent')
        else:
            require(stat.S_ISREG(st.st_mode) and st.st_nlink == 1, 'invalid link')
    return digest([(p.stat().st_dev, p.stat().st_ino) for p in (path.parent.parent, path.parent, path)])


@contextmanager
def exclusive(path, create=False):
    # Isolated fixture only. Probe each file with zero sharing on Windows.
    if os.name == 'nt':
        import ctypes
        from ctypes import wintypes
        api = ctypes.WinDLL('kernel32', use_last_error=True)
        take = api.CreateFileW
        take.argtypes = (wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
                         wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE)
        take.restype = wintypes.HANDLE
        api.CloseHandle.argtypes = (wintypes.HANDLE,)
        handle = take(str(path), 0x80000000, 0, None, 4 if create else 3, 0x200000, None)
        if handle == wintypes.HANDLE(-1).value:
            error = ctypes.get_last_error()
            if error == 32:
                raise ValueError('file in use')
            raise ctypes.WinError(error)
        try:
            yield
        finally:
            require(api.CloseHandle(handle), 'close handle')
    else:
        import fcntl
        with path.open('ab' if create else 'rb') as fh:
            try:
                fcntl.flock(fh, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError as exc:
                raise ValueError('file in use') from exc
            yield


def preflight(path, pinned):
    require(physical(path) == pinned, 'directory replaced')
    for suffix in ('', '-journal', '-shm', '-wal'):
        item = path.with_name(path.name+suffix)
        if item.exists():
            with exclusive(item):
                pass


def initialize(path):
    with closing(open_private(path)) as db:
        db.executescript(OLD)
        db.execute("INSERT INTO directory VALUES('legacy',0)")
        db.execute("INSERT INTO grants VALUES('legacy','slot','k','src','skills',NULL,'d','read',1,0)")
        db.execute("INSERT INTO board_links VALUES('legacy','lib',1,2,'{}')")
        db.execute("INSERT INTO package_drafts VALUES('legacy','id','skills','draft','v1','body')")
        db.execute("INSERT INTO decisions VALUES('legacy',1,1,'enable','skills','k','d')")
        db.execute("INSERT INTO roots VALUES('legacy','src','path','identity','label')")
        db.execute("INSERT INTO versions VALUES('legacy','k','d')")
        db.execute("INSERT INTO snapshots VALUES('legacy','k','body','seal')")
        verify(db, 2)


def memory_copy(db):
    # Python cannot declare INNOCUOUS. Behavioral DML is restricted to this
    # verified, synthetic, in-memory clone. Files stay trusted_schema=OFF.
    clone = open_private(':memory:')
    db.backup(clone)
    verify(clone, 3)
    clone.create_function('dir3_writer', 0, lambda: 1)
    clone.execute('PRAGMA trusted_schema=ON')
    return clone


def isolated_fixture():
    db = open_private(':memory:')
    db.executescript(OLD)
    with tx(db):
        migrate(db)
    with closing(db):
        return memory_copy(db)


def readback(db):
    # Independent read-only connection, no writer function or inherited TEMP objects.
    clone = open_private(':memory:')
    db.backup(clone)
    clone.execute('PRAGMA query_only=ON')
    verify(clone, 3)
    return clone


def authority(db, scope):
    state = []
    for t in ('directory', 'roots', 'versions', 'snapshots', 'grants', 'decisions'):
        state.append([t, sorted(db.execute(f'SELECT * FROM {t} WHERE scope=?', (scope,)).fetchall())])
    return digest(state)


def verify_pin(db, instance, identity, binding):
    verify(db, 3)
    require(db.execute('SELECT * FROM dir3_instance').fetchall() == [(1, instance, binding, identity)],
            'directory identity')


def verify_anchor(db, row):
    scope = row[3]
    seq = one(db, 'SELECT coalesce(max(seq),0) FROM dir3_receipt WHERE scope=?', (scope,))
    require(seq == row[7] and db.execute('SELECT * FROM dir3_receipt WHERE scope=? AND seq=?',
            (scope, seq)).fetchone() == (scope, seq, row[6], row[-1], row[8], row[9]), 'wrong original receipt')
    require(authority(db, scope) == row[9], 'directory state changed')


def apply(db, scope, action, prior, ref, body):
    revision = one(db, 'SELECT coalesce(max(revision),0) FROM decisions WHERE scope=?', (scope,))

    def audit(reason, kind, key, value):
        nonlocal revision
        revision += 1
        db.execute('INSERT INTO decisions VALUES(?,?,?,?,?,?,?)', (scope, revision, 1, reason, kind, key, value))

    if action == 'off':
        db.execute('INSERT OR REPLACE INTO directory VALUES(?,0)', (scope,))
        audit(action, 'directory', '', '')
    for key, parent, source, kind, pack in db.execute(
            'SELECT key,parent,source,kind,digest FROM grants WHERE scope=? ORDER BY key', (scope,)).fetchall():
        if action == 'off' or (source == prior if action == 'remove' else prior and prior in (key, parent)):
            if action in ('suspend', 'off'):
                db.execute("UPDATE grants SET stale=1 WHERE scope=? AND key=?", (scope, key))
            else:
                db.execute('DELETE FROM grants WHERE scope=? AND key=?', (scope, key))
            audit(action, kind, key, pack)
    if action == 'remove':
        db.execute('DELETE FROM roots WHERE scope=? AND source=?', (scope, prior))
        audit(action, 'root', prior, '')
    if ref:
        require(db.execute('SELECT discover FROM directory WHERE scope=?', (scope,)).fetchone() == (1,)
                and db.execute('SELECT identity FROM roots WHERE scope=? AND source=?', (scope, ref['source'])
                               ).fetchone() == (ref['root'],), 'unavailable root')
        if ref['parent']:
            require(db.execute("SELECT key FROM grants WHERE scope=? AND key=? AND revision=? AND stale=0 "
                               "AND kind='plugins' AND access='read'", (scope, ref['parent'], ref['parent_revision'])
                               ).fetchone(), 'unavailable provider')
        require(digest(body) == ref['digest'] and digest([ref['digest'], body]) == ref['seal'], 'bad seal')
        db.execute('INSERT OR IGNORE INTO versions VALUES(?,?,?)', (scope, ref['key'], ref['digest']))
        require(db.execute('SELECT digest FROM versions WHERE scope=? AND key=?',
                           (scope, ref['key'])).fetchone() == (ref['digest'],), 'version changed')
        if ref['access'] == 'read':
            db.execute('INSERT OR IGNORE INTO snapshots VALUES(?,?,?,?)', (scope, ref['key'], body, ref['seal']))
            require(db.execute('SELECT body,seal FROM snapshots WHERE scope=? AND key=?',
                               (scope, ref['key'])).fetchone() == (body, ref['seal']), 'snapshot changed')
        audit(action, ref['kind'], ref['key'], ref['digest'])
        ref['revision'] = revision
        db.execute('INSERT INTO grants VALUES(?,?,?,?,?,?,?,?,?,0)',
                   (scope, ref['slot'], ref['key'], ref['source'], ref['kind'], ref['parent'],
                    ref['digest'], ref['access'], revision))


class Coordinator:
    """Three commits, never an attached database. No read operation changes authority."""
    def __init__(self, tasks, directory, owner, space):
        self.tasks, self.db = tasks, directory
        self.owner, self.space = owner, space
        self.instance = digest([owner, 'fixture'])
        self.tag, self.identity = secrets.token_hex(32), secrets.token_hex(32)
        self.scope = digest([self.tag, space])
        source = digest([space, 'source'])
        with tx(directory):
            directory.execute('INSERT INTO dir3_instance VALUES(1,?,?,?)', (self.instance, self.tag, self.identity))
            directory.execute('INSERT INTO directory VALUES(?,1)', (self.scope,))
            directory.execute('INSERT INTO roots VALUES(?,?,?,?,?)',
                              (self.scope, source, 'fixture', digest([source, 'root']), 'method'))

    def pin(self, db):
        verify_pin(db, self.instance, self.identity, self.tag)

    def prepare(self, action, label='', kind='skills', parent=None, version='1.0',
                access='read', prior=None):
        self.check()
        ref, body = None, None
        if action == 'enable':
            ref, body = fixture(self.tasks, self.owner, self.space, label, kind, parent, version, access)
            ref['scope'] = self.scope
            row = self.db.execute('SELECT key FROM grants WHERE scope=? AND slot=?',
                                  (self.scope, ref['slot'])).fetchone()
            prior = row and row[0]
        with closing(memory_copy(self.db)) as preview:
            apply(preview, self.scope, action, prior, ref, body)
            after = authority(preview, self.scope)
        request = order(self.tasks, self.owner, self.space, action, ref, prior,
                        instance=self.instance, identity=self.identity, tag=self.tag,
                        before=authority(self.db, self.scope), after=after)
        require(request[11] == prior, 'prior mismatch')
        return request, body

    def current(self, row):
        require(row == self.tasks.execute('SELECT * FROM directory_pending WHERE owner_id=? AND space_id=? '
                'ORDER BY epoch DESC LIMIT 1', (self.owner, self.space)).fetchone(), 'stale order')

    def write(self, row, body, fail=False):
        self.current(row)
        require(row[10] != 'quarantine', 'quarantine is a task fence only')
        with tx(self.db):
            self.pin(self.db)
            require(row[3:6] == (self.scope, self.instance, self.identity), 'wrong project')
            require(authority(self.db, self.scope) == row[8], 'changed base')
            apply(self.db, self.scope, row[10], row[11], row[13] and json.loads(row[13]), body)
            require(authority(self.db, self.scope) == row[9], 'changed result')
            if fail:
                raise ValueError('interrupted')
            self.db.execute('INSERT INTO dir3_receipt VALUES(?,?,?,?,?,?)',
                            (self.scope, row[7], row[6], row[-1], row[8], row[9]))

    def inspect(self, row):
        with closing(readback(self.db)) as reader:
            self.pin(reader)
            verify_anchor(reader, row)
            if row[13]:
                ref = json.loads(row[13])
                if ref['access'] == 'read':
                    body, seal = reader.execute('SELECT body,seal FROM snapshots WHERE scope=? AND key=?',
                                                (self.scope, ref['key'])).fetchone()
                    require(seal == ref['seal'] == digest([ref['digest'], body]), 'invalid seal')
                if row[11] and ref['key'] != row[11]:
                    require(not one(reader, 'SELECT count(*) FROM grants WHERE scope=? AND (key=? OR parent=?)',
                                    (self.scope, row[11], row[11])), 'old provider or child')
            return row

    def finish(self, row):
        ack(self.tasks, self.inspect(row))

    def _observed(self, reader, pending=None):
        # Neither a matching maximum revision nor equal content alone proves
        # that the current ledger is the one that committed the original key.
        self.pin(reader)
        project = self.owner, self.space
        head = self.tasks.execute('SELECT seq,result FROM directory_anchor WHERE owner_id=? AND space_id=?',
                                  project).fetchone()
        actual = reader.execute('SELECT seq,operation,request_digest,previous,result FROM dir3_receipt '
                                'WHERE scope=? ORDER BY seq', (self.scope,)).fetchall()
        applied = self.tasks.execute("""SELECT d.seq,d.operation,d.request_digest,d.previous,d.result
            FROM directory_order d JOIN directory_ack a USING(owner_id,space_id,epoch)
            WHERE d.owner_id=? AND d.space_id=? AND a.state='applied' ORDER BY d.epoch""", project).fetchall()
        require(head and len(applied) == head[0], 'missing task anchor')
        committed = pending is not None and len(actual) == len(applied)+1
        if committed:
            require(pending[10] != 'quarantine', 'unexpected quarantine receipt')
            applied.append((pending[7], pending[6], pending[-1], pending[8], pending[9]))
            head = pending[7], pending[9]
        require(applied == actual, 'wrong original receipt')
        require(authority(reader, self.scope) == head[1], 'directory state changed')
        return committed, head

    def reconcile(self, fence):
        # Explicit resolution only, serialized with DIR commits under the sole
        # coordinator. A failed read is never proof of an aborted write.
        self.current(fence)
        pending = self.tasks.execute('SELECT * FROM directory_pending WHERE owner_id=? AND space_id=? '
                                     'ORDER BY epoch', (self.owner, self.space)).fetchall()
        held = fence[10] == 'quarantine'
        require(all(row[3:6] == (self.scope, self.instance, self.identity) for row in pending)
                and (len(pending) == 1 or (held and len(pending) == 2)), 'unexpected pending scope')
        original = pending[0] if pending[0][10] != 'quarantine' else None
        with closing(readback(self.db)) as reader:
            committed, (seq, result) = self._observed(reader, original)
        # A successful, unfenced open needs its ordinary, explicit readback.
        require(held or not committed, 'committed order needs normal readback')
        with tx(self.tasks):
            self.current(fence)
            if original:
                settle(self.tasks, original, 'applied' if committed else 'aborted', fence[2], seq, result)
            if held:
                settle(self.tasks, fence, 'quarantined', fence[2], seq, result)

    def change(self, *args, **kwargs):
        row, body = self.prepare(*args, **kwargs)
        reserve(self.tasks, row)
        self.write(row, body)
        self.finish(row)
        return row[13] and json.loads(row[13])

    def check(self):
        self.pin(self.db)
        row = self.tasks.execute('SELECT * FROM directory_order WHERE owner_id=? AND space_id=? '
                                 'ORDER BY epoch DESC LIMIT 1', (self.owner, self.space)).fetchone()
        if not row:
            require(not one(self.db, 'SELECT count(*) FROM dir3_receipt WHERE scope=?', (self.scope,)),
                    'missing task anchor')
            return
        require(row[3:6] == (self.scope, self.instance, self.identity), 'scope mismatch')
        resolved = self.tasks.execute('SELECT state FROM directory_ack WHERE owner_id=? AND space_id=? AND epoch=?',
                                      row[:3]).fetchone()
        if resolved and resolved[0] != 'applied':
            with closing(readback(self.db)) as reader:
                self._observed(reader)
            return
        self.inspect(row)
        require(one(self.tasks, 'SELECT count(*) FROM directory_ack WHERE owner_id=? AND space_id=? AND epoch=?',
                    row[:3]) == 1, 'unconfirmed order')
