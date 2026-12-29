// Use the original startup script and actual legacy DML on an isolated node:sqlite connection.
// Retain one compiled statement across the DDL change to exercise SQLite's schema invalidation.
import { DatabaseSync } from "node:sqlite"
import { readFileSync } from "node:fs"
import { strict as assert } from "node:assert"
import { createHash } from "node:crypto"

const read = relative => readFileSync(new URL(relative, import.meta.url), "utf8").replaceAll("\r\n", "\n")
const source = read("../../../apps/desktop/electron/extensions/directoryStore.ts")
const schema = source.split("const schema=`")[1].split("`")[0]
const sql = Array.from(source.matchAll(/\.prepare\("((?:INSERT|UPDATE|DELETE) [^"]+)"\)/g), m => m[1])
const db = new DatabaseSync(":memory:")
const fingerprint = () => {
  const records = db.prepare("SELECT type,name,tbl_name,sql FROM main.sqlite_schema ORDER BY type,name").all()
  const rows = records.map(({type,name,tbl_name,sql}) => [type,name,tbl_name,sql?.replaceAll("\r\n","\n") ?? null])
  return createHash("sha256").update(JSON.stringify(rows)).digest("hex")
}
try {
  db.exec(schema)
  assert.equal(fingerprint(), "2255051d01c3e9c9e6784eb667ff77d7d7eecb8a748d01f9ba738de875a2a004")
  db.exec("INSERT INTO directory VALUES('test',1)")
  const saved = db.prepare(sql.find(q => q.startsWith("INSERT OR REPLACE INTO directory ")))
  saved.run("test", 0)
  db.exec(read("./dir3.sql"))
  assert.equal(fingerprint(), read("./dir3.sha256").trim())
  db.exec(schema)
  assert.equal(db.prepare("PRAGMA trusted_schema").get().trusted_schema, 0)
  const reject = op => assert.throws(op, /no such function: (?:main\.)?dir3_writer/)
  reject(() => saved.run("test", 1))
  assert(sql.length >= 12)
  for (const q of sql) reject(() => db.prepare(q).run(...Array(q.split("?").length - 1).fill("test")))
  const tables = db.prepare("SELECT name FROM sqlite_schema WHERE type='table'").all()
  assert.equal(tables.length, 11)
  for (const {name} of tables) {
    assert.match(name, /^[a-z3_]+$/)
    reject(() => db.exec(`DELETE FROM ${name}`))
    reject(() => db.exec(`UPDATE ${name} SET rowid=rowid`))
    reject(() => db.exec(`INSERT INTO ${name} DEFAULT VALUES`))
  }
  assert.equal(db.prepare("SELECT discover FROM directory").get().discover, 0)
  console.log(JSON.stringify({legacy:sql.length, cached:1, fenced:tables.length * 3}))
} finally {
  db.close()
}
