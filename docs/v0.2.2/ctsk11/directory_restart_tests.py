"""Reopen both synthetic ledgers at every durable cut, including the lost reply.

The sealed files are test images, not a recovery utility. Only verified memory
copies register Python writer functions or enable trusted_schema.
"""
from contextlib import closing, contextmanager
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import sqlite3

import assignment_tests as jobs
import directory as d
from directory_tests import Checks
from migration import HERE, idle, require, sandbox


def _seal(path):
    require(path.is_file() and not path.is_symlink() and path.stat().st_nlink == 1, 'unexpected image')
    return sha256(path.read_bytes()).digest()


def _save(folder, state, pair):
    """Close each backup before taking the next. Neither writer may be mid-transaction."""
    require(not pair.tasks.in_transaction and not pair.db.in_transaction, 'uncommitted cut')
    images = []
    for side, db in (('ctsk', pair.tasks), ('dir', pair.db)):
        path = folder / f'{state}-{side}.sqlite3'
        path.touch(exist_ok=False)
        with closing(d.open_private(path)) as image:
            db.backup(image)
            require(d.one(image, 'PRAGMA trusted_schema') == 0, 'trusted file')
        images.append((path, _seal(path)))
    return images


def _load(image, db):
    path, seal = image
    require(_seal(path) == seal, 'image changed')
    with closing(sqlite3.connect(path.as_uri() + '?mode=ro&immutable=1', uri=True)) as src:
        src.execute('PRAGMA trusted_schema=OFF')
        src.execute('PRAGMA query_only=ON')
        require(d.one(src, 'PRAGMA trusted_schema') == 0, 'trusted source')
        src.backup(db)


class Reader(d.Coordinator):
    """Rebind the original synthetic pins. Never initialize either ledger."""
    def __init__(self, tasks, directory, project, pins):
        self.tasks, self.db = tasks, directory
        self.owner, self.space = project
        self.instance, self.tag, self.identity = pins
        self.scope = d.digest([self.tag, self.space])
        self.pin(directory)


@contextmanager
def _reopen(images, project, pins):
    with sandbox() as db, closing(d.open_private(':memory:')) as check:
        _load(images[0], db)
        _load(images[1], check)
        require(d.one(db, 'PRAGMA user_version') == 11 and
                d.fingerprint(db) == (HERE / 'schema.sha256').read_text('ascii').strip(), 'wrong task image')
        with closing(d.memory_copy(check)) as directory:
            yield Reader(db, directory, project, pins)
    require(all(_seal(path) == seal for path, seal in images), 'recovery mutated sealed evidence')


def _seed(source, folder):
    with sandbox() as db, closing(d.isolated_fixture()) as directory:
        source.backup(db)
        with d.tx(db):
            project, (sid,) = jobs._project(db)
        pair = d.Coordinator(db, directory, *project)
        parent = pair.change('enable', 'provider', 'plugins')
        children = [pair.change('enable', label, parent=parent) for label in ('alpha', 'beta')]
        with d.tx(db):
            methods = []
            for child in children:
                method = dict(kind='directory', ref=child, digest=d.digest(child), required=True, purpose='read')
                jobs._scope(db, project, method)
                methods.append(method)
            role = jobs._role(db, project[0])
            jobs._bind(db, project, role, methods)
            root = jobs._prepare(db, project, sid)
            jobs._assign(db, project, sid, root, role[0], methods)
            jobs.old._claim(db, project, root[1])
        jobs._visible(db, root, True)
        replace = pair.prepare('enable', 'provider', 'plugins', version='2.0')
        remove = pair.prepare('remove', prior=parent['source'])
        pins = pair.instance, pair.tag, pair.identity
        return (_save(folder, 'before', pair), project, pins, root, replace, remove,
                {parent['key'], *(child['key'] for child in children)})


def _blocked(pair, project, root, checks):
    db = pair.tasks
    jobs._visible(db, root, False)
    checks.rejects('stale assignment claim', jobs.old._claim, db, project, root[1], 2)
    with jobs._undo(db, 'blocked_attempt'):
        checks.rejects('dispatch closed', jobs.old._dispatch, db, root[2])
    require(db.execute("SELECT generation FROM assignment_claim WHERE assignment_id=?", (root[1],)
                       ).fetchall() == [(1,)], 'replayed or lost original claim')
    require(not d.one(db, 'SELECT count(*) FROM assignment_attempt WHERE assignment_id=?',
                      (root[1],)), 'stale attempt metered')


def _observe(pair, row, old_keys, phase, checks):
    # Read the same operation twice as after a dropped reply. No automatic
    # write, new reservation, substitute key, acknowledgment or re-dispatch.
    before = pair.tasks.total_changes, pair.db.total_changes
    for _ in range(2):
        if phase == 1:
            checks.rejects('wrong original receipt', pair.check)
        elif phase == 2:
            checks.rejects('unconfirmed order', pair.check)
        else:
            pair.check()
        current = {key for key, in pair.db.execute('SELECT key FROM grants WHERE scope=?', (pair.scope,))}
        target = {json.loads(row[13])['key']} if row[13] else set()
        require(current == (old_keys if phase < 2 else target), 'partial plugin cascade')
        active = {key for key, in pair.tasks.execute(
            'SELECT grant_key FROM directory_live WHERE owner_id=? AND space_id=?', row[:2])}
        require(active == (old_keys if phase == 0 else target if phase == 3 else set()), 'premature open')
        sealed = pair.tasks.execute('SELECT * FROM directory_order WHERE owner_id=? AND space_id=? AND operation=?',
                                    (*row[:2], row[6])).fetchall()
        require(sealed == ([row] if phase else []), 'wrong operation after restart')
        require(d.one(pair.db, 'SELECT count(*) FROM dir3_receipt WHERE scope=? AND operation=?',
                      (pair.scope, row[6])) == int(phase >= 2), 'wrong directory receipt count')
        require(d.one(pair.tasks, 'SELECT count(*) FROM directory_ack WHERE owner_id=? AND space_id=? AND operation=?',
                      (*row[:2], row[6])) == int(phase == 3), 'wrong acknowledgment count')
    require((pair.tasks.total_changes, pair.db.total_changes) == before, 'lookup replayed a mutation')


def _idle_without_job(pair, root, expected):
    # Isolate the directory barrier from the unrelated live task approval.
    # Keep the original job runnable outside this rollback-only inventory.
    with jobs._undo(pair.tasks, 'hold_for_inventory'):
        pair.tasks.execute('UPDATE dispatch_gates SET held=1,gate_revision=gate_revision+1 WHERE run_id=?',
                           (root[2],))
        require(bool(idle(pair.tasks)) == expected, 'wrong directory maintenance guard')


def _resolve(folder, images, project, pins, root, swap, body, hold, applied, checks):
    fence = hold or swap
    label = 'applied-held' if applied else 'aborted-held' if hold else 'aborted'
    # No replay during restart. Resolve against the original op and a fresh
    # read-only DIR snapshot, then reopen again to prove the terminal state.
    with _reopen(images, project, pins) as pair:
        _idle_without_job(pair, root, False)
        changes = pair.db.total_changes
        if hold:
            checks.rejects('stale directory readback', d.ack, pair.tasks, swap)
            checks.rejects('stale order', pair.reconcile, swap)
        pair.reconcile(fence)
        require(pair.db.total_changes == changes, 'resolution rewrote DIR')
        resolved = _save(folder, label, pair)
    with _reopen(resolved, project, pins) as pair:
        pair.check()
        _blocked(pair, project, root, checks)
        _idle_without_job(pair, root, True)
        checks.rejects('stale order', pair.write, swap, body)
        checks.rejects('stale order', pair.reconcile, fence)
        checks.rejects('stale directory readback', d.ack, pair.tasks, swap)
        require(not d.one(pair.tasks, 'SELECT count(*) FROM directory_live WHERE owner_id=? AND space_id=?',
                          project), 'original permission reopened')
        seq, result = (swap[7], swap[9]) if applied else (swap[7]-1, swap[8])
        states = ['applied' if applied else 'aborted'] + (['quarantined'] if hold else [])
        require(pair.tasks.execute('SELECT state,fence_epoch,observed_seq,observed_result FROM directory_ack '
                                   'WHERE owner_id=? AND space_id=? AND epoch>=? ORDER BY epoch', swap[:3]
                                   ).fetchall() == [(s, fence[2], seq, result) for s in states], 'wrong resolution')
        require(pair.tasks.execute('SELECT seq,result FROM directory_anchor WHERE owner_id=? AND space_id=?',
                                   project).fetchone() == (seq, result), 'anchor drift')
        # A manually approved replacement has a new order key and a new
        # logical epoch. It replaces the actual slot in DIR, even when the
        # original grant has already disappeared from the eligibility view.
        new, payload = pair.prepare('enable', 'provider', 'plugins', version='3.0')
        prior = json.loads(swap[13])['key'] if applied else swap[11]
        require(new[2] == fence[2]+1 and new[6] != swap[6] and new[7:9] == (seq+1, result)
                and new[11] == prior, 'replacement used an uncommitted anchor')
        d.reserve(pair.tasks, new)
        pair.write(new, payload)
        pair.finish(new)
        pair.check()
        _blocked(pair, project, root, checks)
        require(d.one(pair.tasks, 'SELECT count(*) FROM directory_live WHERE owner_id=? AND space_id=?',
                      project) == 1, 'new grant missing or inherited children')
        _idle_without_job(pair, root, True)
    if not hold:
        # Independent explicit tightening paths after the same failed swap.
        for action, prior in (('disable', swap[11]), ('remove', json.loads(swap[13])['source'])):
            with _reopen(resolved, project, pins) as pair:
                pair.change(action, prior=prior)
                pair.check()
                require(not d.one(pair.db, 'SELECT count(*) FROM grants WHERE scope=?', (pair.scope,)),
                        'tightening left the previous children')
                _idle_without_job(pair, root, True)


def run(db):
    require(not db.in_transaction, 'expected autocommit')
    checks = Checks()
    with TemporaryDirectory(prefix='dir3-cuts-') as temp:
        folder = Path(temp)
        before, project, pins, root, (swap, body), (remove, _), keys = _seed(db, folder)
        require(set(json.loads(swap[12])) == set(json.loads(remove[12])) == keys, 'incomplete closure')
        # The uninterrupted writer produces the cuts. Recovery probes reopen
        # each pair separately and never advance an interrupted operation.
        with _reopen(before, project, pins) as writer:
            _observe(writer, swap, keys, 0, checks)
            jobs._visible(writer.tasks, root, True)
            d.reserve(writer.tasks, swap)
            reserved = _save(folder, 'reserved', writer)
            writer.write(swap, body)
            replaced = _save(folder, 'replaced', writer)
            writer.finish(swap)
            confirmed = _save(folder, 'confirmed', writer)
        for phase, images in enumerate((reserved, replaced, confirmed), 1):
            with _reopen(images, project, pins) as reader:
                _observe(reader, swap, keys, phase, checks)
                _blocked(reader, project, root, checks)
                checks.rejects('directory reservation mismatch', d.reserve, reader.tasks, remove)
        # The other valid ordering. Root removal wins and survives reopen.
        with _reopen(before, project, pins) as writer:
            d.reserve(writer.tasks, remove)
            writer.write(remove, None)
            writer.finish(remove)
            removed = _save(folder, 'removed', writer)
        with _reopen(removed, project, pins) as reader:
            _observe(reader, remove, keys, 3, checks)
            _blocked(reader, project, root, checks)
            checks.rejects('directory reservation mismatch', d.reserve, reader.tasks, swap)
            checks.rejects('stale order', reader.write, swap, body)
            require(not d.one(reader.db, 'SELECT count(*) FROM roots WHERE scope=?', (reader.scope,)),
                    'removed root reappeared')
        # A tighter action arrives after successful DIR readback but before
        # task CAS. It seals the entire scope and cannot claim removal success.
        with _reopen(replaced, project, pins) as writer:
            proof = writer.inspect(swap)
            hold = d.order(writer.tasks, *project, 'quarantine', instance=writer.instance,
                           identity=writer.identity, tag=writer.tag)
            d.reserve(writer.tasks, hold)
            held = _save(folder, 'quarantine', writer)
        with _reopen(held, project, pins) as reader:
            checks.rejects('stale directory readback', d.ack, reader.tasks, proof)
            _blocked(reader, project, root, checks)
            require(not d.one(reader.tasks, 'SELECT count(*) FROM directory_live WHERE owner_id=? AND space_id=?',
                              project), 'late open after quarantine')
        with _reopen(reserved, project, pins) as writer:
            # Same quarantine intent arrived before the DIR commit. These two
            # identical CTSK images require different outcomes, derived from DIR.
            d.reserve(writer.tasks, hold)
            early = _save(folder, 'early-quarantine', writer)
        for images, barrier, applied in ((reserved, None, False), (early, hold, False), (held, hold, True)):
            _resolve(folder, images, project, pins, root, swap, body, barrier, applied, checks)
        # The same names and project are insufficient when only one file was restored.
        for images, why in (((before[0], confirmed[1]), 'wrong original receipt'),
                            ((confirmed[0], before[1]), 'wrong original receipt')):
            with _reopen(images, project, pins) as reader:
                checks.rejects(why, reader.check)
    return checks.count
