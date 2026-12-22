"""P0-A contract probes. Python 3.12+, memory databases and synthetic bindings only."""
from contextlib import closing, contextmanager
from dataclasses import dataclass, replace
from hashlib import sha256
import json
from pathlib import Path
import sqlite3

HERE = Path(__file__).resolve().parent
PHASE1 = HERE.parents[2] / 'v2' / 'phase-1'
MIGRATIONS = HERE.parents[3] / 'crates' / 'agent-storage' / 'migrations'
V2, CORE = (0, 2), (0x43545041, 4)
SQL = (HERE / 'core.sql').read_text('utf-8')
MODE = dict(task_mode='work', revision=1, prompt_ref='plain@1', context_rule='one-human',
            tool_set_ref='empty', environment_rule='none', acceptance_template='human@1',
            recall_rule='none', layout_ref='text@1')


def encode(x):
    # Only ASCII field names, strings, booleans and safe integers in these fixtures.
    return json.dumps(x, ensure_ascii=False, sort_keys=True, separators=(',', ':'))


def digest(x):
    return sha256(encode(x).encode()).hexdigest()


def require(test, reason='ERR_SCOPE_INVALID'):
    if not test:
        raise PermissionError(reason)


def scalar(db, sql, *args):
    return db.execute(sql, args).fetchone()[0]


def put(db, table, **values):
    # Only fixed column names from the trusted fixture.
    fields = ','.join(values)
    marks = ','.join('?' for _ in values)
    require(db.execute(f'INSERT INTO {table} ({fields}) VALUES ({marks})',
                       tuple(values.values())).rowcount == 1)


@contextmanager
def write(db):
    db.execute('BEGIN IMMEDIATE')
    try:
        yield
        db.execute('COMMIT')
    except BaseException:
        if db.in_transaction:
            db.execute('ROLLBACK')
        raise


def memory():
    db = sqlite3.connect(':memory:', autocommit=True)
    db.execute('PRAGMA foreign_keys=ON')
    db.execute('PRAGMA recursive_triggers=ON')
    db.execute('PRAGMA synchronous=FULL')
    db.execute('PRAGMA temp_store=MEMORY')
    db.set_authorizer(lambda code, *_: sqlite3.SQLITE_DENY if code in (
        sqlite3.SQLITE_ATTACH, sqlite3.SQLITE_DETACH) else sqlite3.SQLITE_OK)
    return db


def baseline(db):
    db.executescript((PHASE1 / 'schema.sql').read_text('utf-8'))
    with write(db):
        db.executescript((MIGRATIONS / '002-review.sql').read_text('utf-8'))


def signature(db):
    return db.execute('SELECT type,name,tbl_name,sql FROM main.sqlite_schema ORDER BY type,name').fetchall()


def references():
    with closing(memory()) as db:
        baseline(db)
        v2 = signature(db)
        with write(db):
            db.executescript(SQL)
        return {V2: v2, CORE: signature(db)}


@dataclass(frozen=True)
class Binding:
    # Trusted index and actual file identity are supplied independently in production.
    owner: str = 'owner-a'
    mode: str = 'personal'
    root: str = 'root-a'
    file: str = 'copy-a'
    init: str = 'create-a'
    instance: int = 1
    session: int = 1
    config: int = 1


def verify(db, binding, observed, version):
    require(binding is not None, 'ERR_PROFILE_UNBOUND')
    require(binding.mode == 'personal' and binding.owner and binding.init
            and binding.root and binding.file and (binding.root, binding.file) == observed)
    require(all(type(v) is int and 0 < v < 2**53 for v in
                (binding.instance, binding.session, binding.config)))
    require(tuple(scalar(db, 'PRAGMA ' + key) for key in
                  ('application_id', 'user_version')) == version)
    require(signature(db) == SCHEMAS[version], 'ERR_SCHEMA')
    require(tuple(scalar(db, 'PRAGMA ' + key) for key in
                  ('foreign_keys', 'recursive_triggers', 'synchronous', 'journal_mode'))
            == (1, 1, 2, 'memory'))
    require(not db.execute('PRAGMA foreign_key_check').fetchall())
    require(db.execute('PRAGMA integrity_check').fetchall() == [('ok',)])
    # Table names come from a verified schema, never from a request.
    for (table,) in db.execute("SELECT name FROM pragma_table_list WHERE schema='main' AND strict=1"):
        bad = 'owner_id IS NOT :owner'
        if table not in ('spaces', 'approvals', 'personal_home', 'personal_text'):
            bad += " OR json_extract(scope_json,'$.owner_id') IS NOT :owner"
        require(not db.execute(f'SELECT 1 FROM {table} WHERE {bad} LIMIT 1',
                               {'owner': binding.owner}).fetchone())
    require(not scalar(db, "SELECT count(*) FROM event_outbox WHERE destination='platform_audit'"))
    if version == CORE:
        home = db.execute("""SELECT h.owner_id,h.init_operation_id FROM personal_home h
            JOIN spaces s USING(owner_id,space_id) WHERE s.operation_id=h.init_operation_id""").fetchall()
        require(home == [(binding.owner, binding.init)])


def scope(owner, space, refs=(), privacy='sync_to_platform'):
    return dict(owner_id=owner, source_spaces=[space], source_refs=refs,
                privacy_mode=privacy, policy_revision=1)


def event(db, key, kind, stamp, body, task=None):
    identifier = digest([key, kind, stamp])
    restricted = scope(key['owner_id'], key['space_id'], privacy='local_only')
    row = dict(**key, event_type=kind, payload_json=encode(body),
               privacy_mode='local_only', scope_json=encode(restricted))
    put(db, 'audit_logs', **row, audit_id=identifier, task_id=task)
    put(db, 'event_outbox', **row, event_id=identifier, destination='local', audience='personal')


def initialize(db, b):
    key = dict(owner_id=b.owner, space_id=digest([b.init, 'space']))
    session = digest([b.init, 'session'])
    put(db, 'spaces', **key, privacy_mode='sync_to_platform', manifest_json='{}',
        operation_id=b.init, origin_device_id='fixture', profile_revision=1)
    put(db, 'sessions', **key, session_id=session, privacy_mode='sync_to_platform',
        scope_json=encode(scope(b.owner, key['space_id'])))
    put(db, 'personal_home', **key, singleton=1, session_id=session, init_operation_id=b.init)
    event(db, key, 'personal.initialized', b.init, {'revision': 1})


def inventory(db):
    return (scalar(db, 'SELECT count(*) FROM tasks'),
            scalar(db, """SELECT count(*) FROM tool_journal WHERE state IN
                   ('planned','pending_approval','dispatched','suspended','needs_review')"""),
            scalar(db, "SELECT count(*) FROM tasks WHERE state='needs_review'") +
            scalar(db, "SELECT count(*) FROM approvals WHERE state IN ('pending','approved')"))


def migrate(db, b, observed, interrupt=False):
    # db is the exclusive, non-live candidate. No pointer swap, no live data.
    with write(db):
        verify(db, b, observed, V2)
        before = inventory(db)
        require(before[1:] == (0, 0), 'ERR_NEEDS_REVIEW')
        db.executescript(SQL)
        require(db.in_transaction)
        initialize(db, b)
        if interrupt:
            raise InterruptedError('post-bootstrap')
        require(inventory(db) == before)
        verify(db, b, observed, CORE)

@dataclass(frozen=True)
class Frozen:
    identity: Binding
    task: str = 'root-1'
    intent: str = 'intent-1'
    text: str = '将周五例会改为线上，写一条简短通知。'
    expires: int = 1000


def home(db, b):
    row = db.execute("""SELECT h.space_id,h.session_id FROM personal_home h
        JOIN spaces w USING(owner_id,space_id) JOIN sessions s USING(owner_id,space_id,session_id)
        WHERE h.owner_id=? AND h.init_operation_id=? AND w.deleted_at_ms IS NULL
        AND w.policy_revision=1 AND w.revision=1 AND w.profile_revision=1
        AND w.privacy_mode='sync_to_platform' AND s.privacy_mode=w.privacy_mode
        AND s.policy_revision=1 AND s.state='open'""", (b.owner, b.init)).fetchone()
    require(row)
    return row


def projection(db, b, task):
    space, session = home(db, b)
    row = db.execute("""SELECT p.projection_ref,p.projection_version,t.submit_hash,p.operation_key,p.intent_id
        FROM personal_text p JOIN tasks t USING(owner_id,space_id,task_id,session_id)
        JOIN messages m USING(owner_id,space_id,session_id,message_id)
        WHERE p.owner_id=? AND p.space_id=? AND p.session_id=? AND p.task_id=?
        AND p.grant_revision=1 AND p.policy_revision=1 AND m.revision=1 AND m.deleted_at_ms IS NULL
        AND t.state='blocked' AND t.outcome='pending'""", (b.owner, space, session, task)).fetchone()
    require(row)
    return row


def submit(db, active, frozen, operation, now=100):
    # Only after verified open. The daemon serializes this operation with activation changes.
    require(frozen.identity == active and active.mode == 'personal')
    require(operation and frozen.intent and frozen.task and frozen.text.strip() and '\0' not in frozen.text)
    with write(db):
        space, session = home(db, active)
        key = dict(owner_id=active.owner, space_id=space)
        msg = digest([active.owner, frozen.task, 'input'])
        ref = dict(space_id=space, resource_ref=msg, revision=1, policy_revision=1)
        criteria = [dict(criterion_id='answer', kind='human', required=True,
                         rule={'prompt': '是否接受该通知？'})]
        binding = dict(task_mode='work', space_revision=1, profile_revision=1,
                       profile_digest=digest(MODE))
        limit = dict(version='personal_text_v1', max_model_attempts=1, attempts={},
                     enforcement='local_guard', max_total_tokens=2048, deadline_ms=10000)
        params = dict(space_id=space, session_id=session, task_id=frozen.task,
                      task_mode='work', goal=frozen.text, acceptance={'criteria': criteria},
                      source_refs=[ref], knowledge_refs=[], expected_space_revision=1,
                      expected_profile_revision=1)
        params['preview_digest'] = digest([params, binding, 'space_reasoning', limit, active.config])
        request = digest(params)
        task = dict(**key, task_id=frozen.task, session_id=session)
        prior = db.execute('SELECT 1 FROM tasks WHERE owner_id=? AND space_id=? AND task_id=?',
                           (active.owner, space, frozen.task)).fetchone()
        if prior:
            receipt = projection(db, active, frozen.task)
            require(receipt[2:] == (request, operation, frozen.intent), 'ERR_IDEMPOTENCY_CONFLICT')
            return receipt[:2]
        require(now < frozen.expires and now < limit['deadline_ms'], 'ERR_EXPIRED')
        require(not db.execute("""SELECT 1 FROM personal_text WHERE owner_id=?
                AND (operation_key=? OR intent_id=?)""",
                (active.owner, operation, frozen.intent)).fetchone(), 'ERR_IDEMPOTENCY_CONFLICT')
        data = scope(active.owner, space, [ref])
        scoped = dict(privacy_mode=data['privacy_mode'], scope_json=encode(data))
        ordinal = scalar(db, """SELECT coalesce(max(ordinal),0)+1 FROM messages
                WHERE owner_id=? AND space_id=? AND session_id=?""", active.owner, space, session)
        put(db, 'messages', **key, **scoped, session_id=session, message_id=msg,
            turn_id=digest(['turn', msg]), ordinal=ordinal, role='human', operation_id=msg,
            origin_device_id='fixture', body_json=encode({'text': frozen.text}))
        acceptance = dict(revision=1, scope=data, criteria=[dict(criteria[0], scope=data)])
        put(db, 'tasks', **task, **scoped, root_space_id=space, root_task_id=frozen.task,
            submit_hash=request, goal=frozen.text, state='blocked',
            acceptance_json=encode(acceptance), budget_json=encode(limit))
        projection_ref = digest(['projection', task])
        put(db, 'personal_text', **task, **binding, message_id=msg, operation_key=operation,
            purpose='space_reasoning', intent_id=frozen.intent, policy_revision=1,
            projection_ref=projection_ref, projection_version=1)
        event(db, key, 'task.acceptance', frozen.task,
              dict(projection_ref=projection_ref, revision=1, acceptance_digest=digest(acceptance)),
              frozen.task)
        return projection(db, active, frozen.task)[:2]


def revoke(db, b, task):
    with write(db):
        space, session = home(db, b)
        changed = db.execute("""UPDATE personal_text SET grant_revision=2
            WHERE owner_id=? AND space_id=? AND session_id=? AND task_id=? AND grant_revision=1""",
            (b.owner, space, session, task)).rowcount
        if changed:
            event(db, dict(owner_id=b.owner, space_id=space), 'personal.revoked', task,
                  {'grant_revision': 2}, task)


def fails(expected, fn, code=None):
    try:
        fn()
    except expected as error:
        if code:
            assert getattr(error, 'sqlite_errorcode', None) == code
        return
    raise AssertionError('expected denial')


def seeded(db, owner):
    # A historical local-only root has no admissible Studio or cloud mapping.
    baseline(db)
    key = dict(owner_id=owner, space_id='old')
    data = scope(owner, 'old', privacy='local_only')
    scoped = dict(privacy_mode='local_only', scope_json=encode(data))
    put(db, 'spaces', **key, privacy_mode='local_only', manifest_json='{}',
        operation_id='old', origin_device_id='fixture')
    put(db, 'sessions', **key, **scoped, session_id='history')
    put(db, 'tasks', **key, **scoped, task_id='old', session_id='history', goal='legacy',
        root_space_id='old', root_task_id='old', state='completed',
        acceptance_json=encode(dict(revision=1, scope=data, criteria=[{'kind': 'human'}])))


def check_boundaries(b, actual):
    for other, observed in [(None, actual), (replace(b, mode='enterprise'), actual),
                            (replace(b, owner='other'), actual), (b, ('alias', b.file)),
                            (b, (b.root, 'other-file'))]:
        with closing(memory()) as db:
            seeded(db, b.owner)
            fails(PermissionError, lambda: migrate(db, other, observed))
            verify(db, b, actual, V2)
    for variant in ('studio', 'project', 'forged', 'modified', 'pending', 'mixed', 'platform'):
        with closing(memory()) as db:
            if variant == 'studio':
                db.executescript((MIGRATIONS / 'studio-001.sql').read_text('utf-8'))
                db.executescript((MIGRATIONS / 'studio-modes-001.sql').read_text('utf-8'))
            else:
                seeded(db, b.owner)
                if variant in ('project', 'forged'):
                    db.executescript((MIGRATIONS / '003-project.sql').read_text('utf-8'))
                    db.execute('PRAGMA application_id=0x43473031')
                    if variant == 'forged':
                        db.execute('PRAGMA application_id=0')
                        db.execute('PRAGMA user_version=2')
                elif variant == 'modified':
                    db.execute('DROP TRIGGER task_revision_guard')
                elif variant == 'pending':
                    db.execute("UPDATE tasks SET state='needs_review'")
                elif variant == 'mixed':
                    db.execute("UPDATE sessions SET scope_json='{}'")
                else:
                    db.execute("UPDATE spaces SET privacy_mode='sync_to_platform'")
                    put(db, 'event_outbox', owner_id=b.owner, space_id='old',
                        event_id='e', destination='platform_audit', audience='audit',
                        event_type='test', payload_json='{}', privacy_mode='sync_to_platform',
                        scope_json=encode(scope(b.owner, 'old')))
            fails(PermissionError, lambda: migrate(db, b, actual))
            assert not db.in_transaction
            assert not scalar(db, "SELECT count(*) FROM sqlite_schema WHERE name='personal_home'")
    print('S01: unbound, authority, Studio, G0, schema, pending and scope denials passed')

def check_tasks(db, b, actual):
    item = Frozen(b)
    def submit_one():
        return submit(db, b, item, 'op-a')

    fails(PermissionError, lambda: projection(db, b, 'old'))
    for stale in (replace(b, session=2), replace(b, instance=2), replace(b, config=2)):
        fails(PermissionError, lambda: submit(db, stale, item, 'op-a'))
    fails(PermissionError, lambda: submit(db, b, item, 'op-a', item.expires))
    db.execute("""CREATE TEMP TRIGGER fail_outbox BEFORE INSERT ON main.event_outbox
                  BEGIN SELECT RAISE(ABORT,'outbox fault'); END""")
    fails(sqlite3.IntegrityError, submit_one)
    assert inventory(db) == (1, 0, 0)
    assert scalar(db, 'SELECT count(*) FROM messages') == 0
    assert scalar(db, 'SELECT count(*) FROM audit_logs') == 1
    db.execute('DROP TRIGGER temp.fail_outbox')
    receipt = submit_one()
    assert submit_one() == receipt
    fails(PermissionError, lambda: submit(db, b, replace(item, text='changed'), 'op-a'))
    fails(PermissionError, lambda: submit(db, b, replace(item, task='again'), 'op-b'))
    fails(PermissionError, lambda: submit(db, b, replace(item, task='new', intent='new'), 'op-a'))
    assert scalar(db, 'SELECT count(*) FROM personal_text') == 1
    assert scalar(db, 'SELECT count(budget_json) FROM tasks') == 1
    assert scalar(db, 'SELECT count(*) FROM messages') == 1
    assert scalar(db, 'SELECT count(*) FROM tool_journal') == 0
    assert scalar(db, "SELECT count(*) FROM tasks WHERE state='blocked' AND outcome='pending'") == 1
    fails(sqlite3.IntegrityError, lambda: db.execute("UPDATE tasks SET state='running'"))
    fails(sqlite3.IntegrityError, lambda: db.execute('UPDATE personal_text SET projection_version=2'))
    second = replace(item, task='root-2', intent='intent-2')
    submit(db, b, second, 'op-b')
    # A failed revocation write may not be mistaken for a durable success.
    db.execute("""CREATE TEMP TRIGGER stop_revoke BEFORE INSERT ON main.audit_logs
                  BEGIN SELECT RAISE(ABORT,'audit fault'); END""")
    fails(sqlite3.IntegrityError, lambda: revoke(db, b, item.task))
    assert scalar(db, "SELECT grant_revision FROM personal_text WHERE task_id=?", item.task) == 1
    db.execute('DROP TRIGGER temp.stop_revoke')
    revoke(db, b, item.task)
    revoke(db, b, item.task)
    fails(PermissionError, submit_one)
    fails(sqlite3.IntegrityError, lambda: db.execute('UPDATE personal_text SET grant_revision=1'))
    for table in ('audit_logs', 'event_outbox'):
        rows = db.execute(f'SELECT payload_json FROM {table}').fetchall()
        assert len(rows) == 4 and all(item.text not in payload for payload, in rows)
    with closing(memory()) as restored:
        db.backup(restored)
        verify(restored, b, actual, CORE)
        fails(PermissionError, lambda: projection(restored, b, item.task))
        assert projection(restored, b, second.task)[:2] == submit(restored, b, second, 'op-b')
        assert inventory(restored) == (3, 0, 0)
    print('S01/S02/S04: atomic local submit, idempotency, revoke and recovery passed')


def main():
    if not __debug__:
        raise RuntimeError('run without optimization')
    b = Binding()
    actual = ('root-a', 'copy-a')
    check_boundaries(b, actual)
    with closing(memory()) as fresh:
        baseline(fresh)
        migrate(fresh, b, actual)
        assert home(fresh, b) == (digest([b.init, 'space']), digest([b.init, 'session']))
        assert inventory(fresh) == (0, 0, 0)
        assert scalar(fresh, 'SELECT count(*) FROM sessions') == 1
    with closing(memory()) as original, closing(memory()) as candidate, closing(memory()) as reopened:
        seeded(original, b.owner)
        original.execute('PRAGMA query_only=ON')
        verify(original, replace(b, file='original'), ('root-a', 'original'), V2)
        original.backup(candidate)
        pages = scalar(candidate, 'PRAGMA page_count')
        candidate.execute(f'PRAGMA max_page_count={pages + 1}')
        fails(sqlite3.OperationalError, lambda: migrate(candidate, b, actual), sqlite3.SQLITE_FULL)
        verify(candidate, b, actual, V2)
        candidate.execute(f'PRAGMA max_page_count={pages + 256}')
        fails(InterruptedError, lambda: migrate(candidate, b, actual, interrupt=True))
        verify(candidate, b, actual, V2)
        assert scalar(candidate, 'SELECT count(*) FROM spaces') == 1
        assert scalar(candidate, 'SELECT count(*) FROM event_outbox') == 0
        migrate(candidate, b, actual)
        candidate.backup(reopened)
        verify(reopened, b, actual, CORE)
        fails(PermissionError, lambda: verify(reopened, replace(b, init='other'), actual, CORE))
        fails(PermissionError, lambda: migrate(reopened, b, actual))
        assert scalar(reopened, 'SELECT count(*) FROM personal_home') == 1
        assert inventory(reopened) == inventory(original) == (1, 0, 0)
        print('S01: SQLITE_FULL, interruption, rollback, retry and verified copy passed')
        check_tasks(reopened, b, actual)
        verify(original, replace(b, file='original'), ('root-a', 'original'), V2)
    print('P0-A core contract OK, SQLite', sqlite3.sqlite_version)


if __name__ == '__main__':
    SCHEMAS = references()
    main()
