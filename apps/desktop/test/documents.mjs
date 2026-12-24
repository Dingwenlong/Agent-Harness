import assert from "node:assert/strict"
import { createHash } from "node:crypto"
import { copyFile, mkdtemp, rm } from "node:fs/promises"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { build } from "esbuild"
import { CFB, utils, write } from "@e965/xlsx"
import { zipSync } from "fflate"

// Synthetic fixtures contain no local user files. Exercise the exact worker
// shipped with the desktop build, including its PDF.js and legacy readers.
function word() {
  const p = s => "<w:p><w:r><w:t>" + s + "</w:t></w:r></w:p>"
  const row = values => "<w:tr>" + values.map(s => "<w:tc>" + p(s) + "</w:tc>").join("") + "</w:tr>"
  const xml = '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>' +
    p("差旅报销") + "<w:del>" + p("旧政策") + "</w:del><w:tbl>" + row(["城市", "上限"]) +
    row(["北京", "500"]) + "</w:tbl></w:body></w:document>"
  return Buffer.from(zipSync({ "word/document.xml": Buffer.from(xml) }))
}
function legacyWord(s) {
  const cfb = CFB.utils.cfb_new(), body = Buffer.alloc(4096), table = Buffer.alloc(4096)
  body.writeUInt16LE(0xa5ec)
  body.writeUInt32LE(1024, 0x18)
  body.writeUInt32LE(s.length, 0x4c)
  body.write(s, 1024, "utf16le")
  table[0] = 2
  table.writeUInt32LE(16, 1)
  table.writeUInt32LE(s.length, 9)
  table.writeUInt32LE(1024, 15)
  CFB.utils.cfb_add(cfb, "WordDocument", body)
  CFB.utils.cfb_add(cfb, "0Table", table)
  return Buffer.from(CFB.write(cfb, { type: "buffer" }))
}
function excel(bookType) {
  const book = utils.book_new()
  utils.book_append_sheet(book, utils.aoa_to_sheet([["城市", null, "上限"], ["北京", null, 500]]), "差旅")
  utils.book_append_sheet(book, utils.aoa_to_sheet([["隐藏工作表"]]), "草稿")
  utils.book_set_sheet_visibility(book, 1, 1)
  return Buffer.from(write(book, { type: "buffer", bookType }))
}
function pdf(text) {
  const body = "BT /F1 12 Tf 10 30 Td (" + text + ") Tj ET"
  const objects = ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>", "<< /Length " + body.length + " >>\nstream\n" + body + "\nendstream"]
  let file = "%PDF-1.4\n", xref = "xref\n0 6\n0000000000 65535 f \n"
  objects.forEach((content, index) => {
    xref += String(file.length).padStart(10, "0") + " 00000 n \n"
    file += (index + 1) + " 0 obj\n" + content + "\nendobj\n"
  })
  return Buffer.from(file + xref + "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n" + file.length + "\n%%EOF\n")
}

const scratch = await mkdtemp(join(tmpdir(), "centaurus-documents-"))
try {
  const outfile = join(scratch, "documents.cjs")
  await build({ entryPoints: ["electron/native/documents.ts"], outfile, bundle: true, platform: "node", target: "node22" })
  await copyFile(process.argv[2] ?? "dist/documentWorker.mjs", join(scratch, "documentWorker.mjs"))
  const { isDocument, parseDocument, importDocument, readOriginal, isImageOnlyPdfError } = createRequire(import.meta.url)(outfile)
  for (const ext of ["zip", "docm", "xlsm", "exe", "constructor"]) assert.equal(isDocument("a." + ext), false)
  assert.equal((await parseDocument("a.TXT", Buffer.from("\ufeff中文", "utf16le"))).text, "中文")
  assert.equal((await parseDocument("a.md", Buffer.from("# 保留\r\n"))).text, "# 保留\r\n")
  await assert.rejects(parseDocument("../a.md", Buffer.from("s")))
  await assert.rejects(parseDocument("a.txt", Buffer.alloc(1048577)), /超过限制/)
  await assert.rejects(parseDocument("a.txt", Buffer.from([0xff])), /UTF-8/)
  await assert.rejects(parseDocument("a.docx", Buffer.from("invalid")))
  await assert.rejects(parseDocument("a.xlsx", Buffer.from(zipSync({ "xl/vbaProject.bin": new Uint8Array() }))), /含宏/)
  const stored = Buffer.from(zipSync({ "word/document.xml": Buffer.from("<test/>") }, { level: 0 }))
  const directory = stored.indexOf(Buffer.from("PK\x01\x02"))
  assert.ok(directory > 0)
  assert.equal(stored.readUInt16LE(directory + 10), 0)
  stored.writeUInt32LE(0, directory + 24)
  await assert.rejects(parseDocument("bad.docx", stored), /条目大小无效/)
  // Launch in a single turn. Both success and failure must release the slot.
  const [first, second, third] = await Promise.allSettled([
    parseDocument("one.docx", word()), parseDocument("two.docx", stored),
    parseDocument("three.csv", Buffer.from("1,2")),
  ])
  assert.equal(first.status, "fulfilled")
  assert.match(second.reason.message, /条目大小无效/)
  assert.match(third.reason.message, /已有两份文档/)
  await Promise.all([parseDocument("one.docx", word()), parseDocument("two.csv", Buffer.from("1,2"))])
  assert.match((await parseDocument("a.csv", Buffer.from('城市,上限\r\n"北京,市区",500'))).text, /【CSV A2:B2】城市=北京,市区 \| 上限=500/)
  for (const ext of ["xlsx", "xls"]) {
    const { text } = await parseDocument("a." + ext, excel(ext))
    assert.match(text, /【差旅 A2:C2】城市=北京 \| 上限=500/)
    assert.doesNotMatch(text, /隐藏工作表/)
  }
  assert.match((await parseDocument("a.doc", legacyWord("上限为 500 元"))).text, /上限为 500 元/)
  assert.equal((await parseDocument("a.pdf", pdf("Hello"))).text, "【第 1 页】Hello")
  await assert.rejects(parseDocument("a.pdf", pdf("")), isImageOnlyPdfError)
  await assert.rejects(parseDocument("a.pdf", Buffer.from("not pdf")), error => !isImageOnlyPdfError(error))
  const bytes = word(), folder = "a".repeat(64)
  const called = await importDocument(async cmd => cmd, "原件.docx", bytes, 7, folder)
  assert.equal(called.op, "import_document")
  assert.equal(called.previous, 7)
  assert.equal(called.folder_key, folder)
  assert.equal(Buffer.from(called.data, "base64").toString(), "【段落 1】差旅报销\n【表 1 A1:B1】A=城市 | B=上限\n【表 1 A2:B2】城市=北京 | 上限=500")
  const asset = { name: called.name, origin: "import", id: 8, original_hash: createHash("sha256").update(bytes).digest("hex") }
  const original = await readOriginal(async cmd => {
    assert.deepEqual(cmd, { op: "read_original", id: 8 })
    return { data: called.original }
  }, asset)
  assert.deepEqual(original, { ext: "docx", bytes })
  await assert.rejects(readOriginal(async () => ({ data: called.data }), asset), /原件/)
  console.log("Document extraction, source coordinates, limits and original verification passed")
} finally {
  await rm(scratch, { recursive: true, force: true })
}
