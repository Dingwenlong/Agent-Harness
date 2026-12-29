"""CTSK maintenance guard, using the frozen ledger fixture, never a package installer."""
import runpy
import sys

from migration import B2, idle, old, require, sandbox

sys.path.insert(0, str(B2))
try:
    skill_fixture = runpy.run_path(str(B2 / 'assignment_tests.py'))['_skill']
finally:
    sys.path.pop(0)


def _publication(db, key):
    return db.execute("""SELECT s.slug,s.version,s.package_hash,j.task_id,j.execution_id,a.approval_id,
        a.request_hash,a.state,j.state,s.state FROM skills s
        JOIN tool_journal j ON j.execution_id=s.publish_id AND j.owner_id=s.owner_id AND j.space_id=s.space_id
        JOIN approvals a ON a.approval_id=s.approval_id AND a.execution_id=j.execution_id
            AND a.owner_id=s.owner_id AND a.space_id=s.space_id
        WHERE s.publish_id=? AND j.tool_name='skill.publish' AND j.request_hash=a.request_hash""", (key,)).fetchall()


class Inventory:
    """Observe committed ledger states without changing the frozen fixture's statements."""
    def __init__(self, db):
        self.db = db
        self.reservation = self.key = None
        self.refused = 0

    def execute(self, sql, args=()):
        result = self.db.execute(sql, args)
        if sql.startswith("UPDATE skills SET state='publishing'"):
            self.key = args[0]
        elif not (self.key and sql.startswith("UPDATE tool_journal SET state='completed'")):
            return result
        # Distinguish a dispatched journal from the skills-only barrier.
        with sandbox() as reopened:
            require(not self.db.in_transaction, 'uncommitted fixture')
            self.db.backup(reopened)
            records = _publication(reopened, self.key)
            require(len(records) == 1, 'ambiguous publication')
            journal = 'dispatched' if self.reservation is None else 'completed'
            require(records[0][-3:] == ('consumed', journal, 'publishing'), 'wrong publication state')
            if self.reservation is None:
                self.reservation = records[0][:-3]
            else:
                require(self.reservation == records[0][:-3], 'replaced publication')
                require(old.idle(reopened), 'another blocker masked publishing')
            require(not idle(reopened), 'maintenance admitted during publication')
            self.refused += 1
        return result


def run(source):
    require(not source.in_transaction, 'expected committed synthetic image')
    with sandbox() as db:
        source.backup(db)
        owner, space, sid = db.execute('SELECT owner_id,space_id,session_id FROM personal_home').fetchone()
        require(idle(db), 'fixture must start idle')
        initial = old.facts(db)[2]
        inventory = Inventory(db)
        entry = skill_fixture(inventory, (owner, space), sid)
        require(inventory.refused == 2 and idle(db), 'incomplete publication transition')
        require(inventory.reservation[:3] == (entry['id'], 1, entry['digest']), 'different skill')
        expected = [(*inventory.reservation, 'consumed', 'completed', 'active')]
        with sandbox() as reopened:
            db.backup(reopened)
            require(_publication(reopened, inventory.key) == expected, 'original publication lost')
            require(idle(reopened), 'completed publication remained pending')
            final = old.facts(reopened)[2]
            for name in ('tasks', 'approvals', 'tool_journal', 'skills'):
                require(final[name][0] == initial[name][0] + 1, 'extra publication row')
            for name in initial:
                if name.startswith(('learning_', 'directory_', 'method_', 'bot_')):
                    require(initial[name] == final[name], 'unexpected second ledger')
        return inventory.refused
