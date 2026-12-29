"""Isolated fixtures. Only the assignment probes below synthesize a DIR readback."""
from contextlib import closing
import json
from pathlib import Path
import sqlite3
import subprocess
from tempfile import TemporaryDirectory

import directory as d
from migration import sandbox


def _parent(db, owner, space):
    row = db.execute("SELECT ref_json FROM directory_live WHERE owner_id=? AND space_id=? AND kind='plugins'",
                     (owner, space)).fetchone()
    return row and json.loads(row[0])


def _enable(db, owner, space, *args):
    ref, _ = d.fixture(db, owner, space, *args)
    row = d.order(db, owner, space, 'enable', ref)
    d.reserve(db, row)
    d.ack(db, row)
    return ref


def grant(db, owner, space, label='first'):
    parent = _parent(db, owner, space) or _enable(db, owner, space, 'provider', 'plugins')
    return d.encode(_enable(db, owner, space, label, 'skills', parent))


def revoke(db, owner, space):
    row = d.order(db, owner, space, 'disable', prior=_parent(db, owner, space)['key'])
    d.reserve(db, row)
    d.ack(db, row)


class Checks:
    def __init__(self):
        self.count = 0

    def rejects(self, text, fn, *args):
        try:
            fn(*args)
        except (sqlite3.Error, ValueError) as err:
            if text not in str(err):
                raise
            self.count += 1
        else:
            raise AssertionError(f'expected {text}')


def _disk(root, checks):
    lock = root / 'centaurus.lock'
    folder = root / 'project-tasks'
    folder.mkdir()
    path = folder / 'extension-directory.sqlite3'
    image = root / 'verified.sqlite3'
    d.initialize(path)
    pin = d.physical(path)
    with d.exclusive(lock, True):
        # The second window resolves the same physical lock through an alternate path.
        def probe():
            with d.exclusive(folder / '..' / lock):
                pass
        checks.rejects('file in use', probe)
        with closing(d.open_private(path)) as db, closing(d.open_private(image)) as saved:
            if d.os.name == 'nt':
                checks.rejects('file in use', d.preflight, path, pin)
            db.backup(saved)
            d.verify(saved, 2)
            old = d.legacy_rows(saved)
            d.require(all(old.values()) and d.legacy_rows(db) == old, 'incomplete copy')
            with closing(d.open_private(path)) as second:
                db.execute('BEGIN EXCLUSIVE')
                checks.rejects('locked', second.execute, 'BEGIN IMMEDIATE')
                db.rollback()
            with closing(d.open_private(':memory:')) as bad:
                saved.backup(bad)
                bad.execute('DROP TRIGGER decisions_fixed')
                with d.tx(bad):
                    checks.rejects('directory schema', d.migrate, bad)
                d.require(d.legacy_rows(bad) == old, 'bad source changed')
        d.preflight(path, pin)
        with closing(d.open_private(path)) as db:
            def interrupted():
                with d.tx(db):
                    d.migrate(db, True)
            checks.rejects('interrupted', interrupted)
            d.verify(db, 2)
            with d.tx(db):
                d.migrate(db)
        with closing(d.open_private(path)) as db, closing(d.open_private(image)) as saved:
            d.verify(db, 3)
            d.verify(saved, 2)
            checks.rejects('directory schema', d.verify, saved, 3)
            checks.rejects('directory schema', d.verify, db, 2)
            d.require(d.physical(path) == pin and d.legacy_rows(saved) == d.legacy_rows(db) == old,
                      'directory rows changed')
            checks.rejects('dir3_writer', db.execute, 'DELETE FROM grants')
            # Never adopt a new copy after a lock loss, a rebuild or a post-cutover write.
            expected = db.serialize()

            def restore(candidate, locked):
                d.require(locked and d.physical(path) == pin and candidate.serialize() == expected, 'restore denied')
                d.verify(saved, 2)
                d.require(d.legacy_rows(saved) == old, 'changed backup')
                saved.backup(candidate)

            checks.rejects('restore denied', restore, db, False)
            with closing(d.memory_copy(db)) as changed:
                changed.execute("INSERT INTO directory VALUES('later',1)")
                checks.rejects('restore denied', restore, changed, True)
            restore(db, True)
        with closing(d.open_private(path)) as db:
            d.verify(db, 2)
            d.require(d.physical(path) == pin and d.legacy_rows(db) == old, 'failed original restore')
        side = path.with_name(path.name + '-journal')
        side.hardlink_to(image)
        checks.rejects('invalid link', d.preflight, path, pin)
        side.unlink()
        path.rename(folder / 'replaced.sqlite3')
        d.initialize(path)
        checks.rejects('directory replaced', d.preflight, path, pin)


def _board(directory, checks):
    directory.execute("INSERT INTO board_links VALUES('scope','lib',1,2,'{}')")
    directory.execute("INSERT INTO dir3_quarantine VALUES('scope','lib',1,2,'op')")
    d.require(d.one(directory, 'SELECT count(*) FROM dir3_layout') == 0, 'board not isolated')
    checks.rejects('board pending', directory.execute,
                   "INSERT OR REPLACE INTO board_links VALUES('scope','lib',1,3,'{}')")
    checks.rejects('board pending', directory.execute, 'UPDATE board_links SET revision=3')
    with d.tx(directory):
        d.require(directory.execute("DELETE FROM board_links WHERE scope='scope' AND library='lib' AND board=1 "
                                    "AND revision=2").rowcount == 1, 'board revision')
        directory.execute("DELETE FROM dir3_quarantine WHERE operation='op'")
    directory.execute("INSERT INTO board_links VALUES('scope','lib',1,1,'new')")
    d.require(d.one(directory, 'SELECT layout FROM dir3_layout') == 'new', 'layout inherited')
    d.require(not d.one(directory, 'SELECT count(*) FROM dir3_receipt'), 'authority advanced')
    directory.create_function('dir3_writer', 0, lambda: 0)
    checks.rejects('obsolete directory writer', directory.execute, 'DELETE FROM board_links')
    directory.create_function('dir3_writer', 0, lambda: 1)
    with closing(d.readback(directory)) as reader:
        checks.rejects('no such function', reader.execute, 'SELECT dir3_writer()')


def _changed(row, index, value):
    changed = (*row[:index], value, *row[index+1:-1])
    return (*changed, d.digest(changed))


def _recover(pair, row):
    # Reopen committed images through fresh connections. A lookup must never
    # replay the DIR transaction or attempt to finish the CTSK reservation.
    d.require(not pair.tasks.in_transaction and not pair.db.in_transaction, 'uncommitted recovery')
    with sandbox() as tasks, closing(d.readback(pair.db)) as directory:
        pair.tasks.backup(tasks)
        tasks.execute('PRAGMA query_only=ON')
        order = tasks.execute("SELECT * FROM directory_order WHERE owner_id=? AND space_id=? AND operation=?",
                              (*row[:2], row[6])).fetchone()
        d.require(order == row, 'operation conflict')
        pair.pin(directory)
        if not d.one(directory, 'SELECT count(*) FROM dir3_receipt WHERE scope=? AND operation=?', (row[3], row[6])):
            d.require(d.authority(directory, row[3]) == row[8], 'unrelated changes')
            return 'blocked_before_dir'
        d.verify_anchor(directory, row)
        if not d.one(tasks, 'SELECT count(*) FROM directory_ack WHERE owner_id=? AND space_id=? AND epoch=?', row[:3]):
            return 'blocked_before_ack'
        return 'confirmed'


def _chain(db, directory, owner, space, checks, stale):
    pair = d.Coordinator(db, directory, owner, space)
    with closing(d.readback(directory)) as old:
        row, body = pair.prepare('enable', 'provider', 'plugins')
        d.reserve(db, row)
        checks.rejects('wrong original receipt', pair.check)
        checks.rejects('bad seal', pair.write, row, 'wrong')
        pair.write(row, body)
        checks.rejects('unconfirmed order', pair.check)
        checks.rejects('wrong original receipt', d.verify_anchor, old, row)
        checks.rejects('stale directory readback', d.ack, db, _changed(row, 9, d.digest('invalid')))
        pair.finish(row)
    active = pair.tasks
    try:
        pair.tasks = stale
        checks.rejects('missing task anchor', pair.check)
    finally:
        pair.tasks = active

    def names():
        return {k for k, in db.execute('SELECT grant_key FROM directory_eligible WHERE owner_id=? AND space_id=?',
                                       (owner, space))}

    p = _parent(db, owner, space)
    a = pair.change('enable', 'one', parent=p)
    b = pair.change('enable', 'two', parent=p)
    pair.change('enable', 'tool', 'tools', parent=p)
    lost = pair.change('enable', 'stale', parent=p)
    pair.change('suspend', prior=lost['key'])
    pair.change('enable', 'index', parent=p, access='index')
    fixed = pair.change('enable', 'independent')
    d.require(names() == {a['key'], b['key'], fixed['key']}, 'index or tool acquired read access')
    row, body = pair.prepare('enable', 'provider', 'plugins', version='2')
    race, _ = pair.prepare('enable', 'provider', 'plugins', version='3')
    d.require(len(json.loads(row[12])) == 6 and lost['key'] in json.loads(row[12]),
              'provider closure omitted a suspended child')
    checks.rejects('directory reservation mismatch', d.reserve, db, _changed(row, 12, d.encode([p['key']])))
    checks.rejects('directory reservation mismatch', d.reserve, db, _changed(row, 11, None))
    checks.rejects('invalid directory reference', d.reserve, db, _changed(row, 4, d.digest('rebuild')))
    checks.rejects('directory reservation mismatch', d.reserve, db, _changed(row, 7, 1))
    checks.rejects('directory reservation mismatch', d.reserve, db, _changed(row, 8, d.digest('wrong')))
    for key in ('scope', 'key', 'seal'):
        checks.rejects('invalid directory reference', d.reserve, db, _changed(
            row, 13, d.encode({**json.loads(row[13]), key: 'invalid'})))
    d.require(names() == {a['key'], b['key'], fixed['key']} and d.authority(directory, pair.scope) == row[8],
              'failed reservation modified prior authority')
    d.reserve(db, row)
    checks.rejects('directory reservation mismatch', d.reserve, db, race)
    checks.rejects('stale order', pair.write, race, body)
    d.require(names() == {fixed['key']}, 'missed first-phase fence')
    d.require(_recover(pair, row) == 'blocked_before_dir', 'replayed reservation')
    checks.rejects('operation conflict', _recover, pair, _changed(row, 9, d.digest('swapped')))
    checks.rejects('interrupted', pair.write, row, body, True)
    checks.rejects('wrong original receipt', pair.check)
    d.require(d.authority(directory, pair.scope) == row[8], 'partial cascade')
    pair.write(row, body)
    d.require(_recover(pair, row) == 'blocked_before_ack', 'readback was automatically confirmed')
    checks.rejects('changed base', pair.write, row, body)
    checks.rejects('unconfirmed order', pair.check)
    d.require(names() == {fixed['key']}, 'opened before readback')
    pair.finish(row)
    d.require(_recover(pair, row) == 'confirmed', 'missed original receipt')
    pair.check()
    d.require(names() == {fixed['key']}, 'reactivated old children')
    checks.rejects('fixed reservation', db.execute, 'UPDATE directory_order SET seq=seq')
    checks.rejects('retain readback', db.execute, 'DELETE FROM directory_ack')
    checks.rejects('fixed directory record', directory.execute, 'UPDATE dir3_receipt SET seq=seq')
    checks.rejects('directory sequence', directory.execute, 'INSERT INTO dir3_receipt SELECT * FROM dir3_receipt')
    checks.rejects('unavailable provider', pair.prepare, 'enable', 'one', 'skills', p)
    checks.rejects('directory identity', d.verify_pin, directory, 'different', pair.identity, pair.tag)
    # Lost notification: each physical attempt checks the current gates. A later
    # tightening may supersede even an independently read, as yet unapplied receipt.
    pending, body = pair.prepare('enable', 'other')
    d.reserve(db, pending)
    pair.write(pending, body)
    proof = pair.inspect(pending)
    hold = d.order(db, owner, space, 'quarantine', instance=pair.instance, identity=pair.identity, tag=pair.tag)
    d.reserve(db, hold)
    checks.rejects('stale directory readback', d.ack, db, proof)
    checks.rejects('stale directory readback', d.ack, db, hold)
    checks.rejects('stale directory readback', d.settle, db, hold, 'quarantined', hold[2], pending[7], pending[9])
    checks.rejects('stale directory readback', d.settle, db, proof, 'applied', hold[2], pending[7]-1, pending[8])
    # A caller cannot borrow the fence epoch and commit only the first terminal row.
    # Pause between the two inserts to check the raw intermediate view as well.
    def incomplete():
        with d.tx(db):
            d.settle(db, proof, 'applied', hold[2], pending[7], pending[9])
            d.require(not names(), 'temporary opening under quarantine')
    checks.rejects('FOREIGN KEY constraint failed', incomplete)
    checks.rejects('stale order', pair.reconcile, pending)
    checks.rejects('quarantine is a task fence only', pair.write, hold, None)
    checks.rejects('directory reservation mismatch', d.reserve, db,
                   d.order(db, owner, space, 'quarantine', instance=pair.instance, identity=pair.identity, tag=pair.tag))
    pair.reconcile(hold)
    pair.check()
    checks.rejects('stale directory readback', d.ack, db, proof)
    checks.rejects('stale order', pair.reconcile, hold)
    d.require(not names(), 'late receipt reopened authority')


def _bootstrap(pair, checks):
    # A first-ever failure must restore the zero sequence. Neither changed
    # grants at the same sequence nor an unreadable instance is a negative proof.
    row, body = pair.prepare('enable', 'first')
    d.reserve(pair.tasks, row)
    checks.rejects('interrupted', pair.write, row, body, True)
    checks.rejects('stale directory readback', d.settle, pair.tasks, row, 'aborted', row[2], row[7], row[9])
    with closing(d.memory_copy(pair.db)) as altered:
        altered.execute('UPDATE directory SET discover=0')
        original = pair.db
        try:
            pair.db = altered
            checks.rejects('directory state changed', pair.reconcile, row)
        finally:
            pair.db = original
    pair.reconcile(row)
    checks.rejects('stale order', pair.write, row, body)
    checks.rejects('stale directory readback', d.ack, pair.tasks, row)
    pair.check()
    again, body = pair.prepare('enable', 'first')
    d.require(again[2] == 2 and again[7:9] == row[7:9] and again[6] != row[6], 'failed genesis advanced DIR')
    d.reserve(pair.tasks, again)
    pair.write(again, body)
    checks.rejects('committed order needs normal readback', pair.reconcile, again)
    pair.finish(again)
    pair.check()
    hold = d.order(pair.tasks, pair.owner, pair.space, 'quarantine', instance=pair.instance,
                   identity=pair.identity, tag=pair.tag)
    d.reserve(pair.tasks, hold)
    checks.rejects('stale directory readback', d.settle, pair.tasks, hold, 'aborted', hold[2], again[7], again[9])
    pair.reconcile(hold)
    pair.check()
    d.require(not d.one(pair.tasks, 'SELECT count(*) FROM directory_live'), 'revived old permission')
    pair.change('enable', 'first')
    pair.check()


def run(db):
    checks = Checks()
    node = subprocess.run(['node', '--no-warnings', str(d.HERE / 'legacy.mjs')], check=True,
                          stdout=subprocess.PIPE, encoding='utf8')
    evidence = json.loads(node.stdout)
    d.require(evidence == dict(legacy=13, cached=1, fenced=33), 'old writer coverage')
    checks.count += sum(evidence.values())
    with TemporaryDirectory(prefix='dir3-') as work:
        _disk(Path(work), checks)
    owner, space = db.execute('SELECT owner_id,space_id FROM personal_home').fetchone()
    d.require(not db.in_transaction, 'expected private autocommit connection')
    _scenarios(db, checks, owner, space)
    return checks.count


def _scenarios(source, checks, owner, space):
    for action in ('chain', 'bootstrap', 'suspend', 'disable', 'off', 'remove', 'downgrade'):
        with sandbox() as db, closing(d.isolated_fixture()) as directory:
            source.backup(db)
            if action == 'chain':
                _board(directory, checks)
                _chain(db, directory, owner, space, checks, source)
                continue
            pair = d.Coordinator(db, directory, owner, space)
            if action == 'bootstrap':
                _bootstrap(pair, checks)
                continue
            leaf = pair.change('enable', 'one')
            if action == 'downgrade':
                pair.change('enable', 'one', access='index')
            else:
                prior = None if action == 'off' else leaf['source' if action == 'remove' else 'key']
                pair.change(action, prior=prior)
            pair.check()
            d.require(not d.one(db, 'SELECT count(*) FROM directory_eligible WHERE owner_id=? AND space_id=?',
                                (owner, space)), 'stale read grant')
            directory.execute('UPDATE directory SET discover=1-discover')
            checks.rejects('directory state changed', pair.check)
