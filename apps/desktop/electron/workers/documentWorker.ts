import { parentPort, workerData } from "node:worker_threads"
import { unzipSync, zipSync } from "fflate"
import { read, utils } from "@e965/xlsx"
import { parse } from "csv-parse/sync"
import { SaxesParser } from "saxes"
import { getDocumentProxy } from "unpdf"
import { decodeDocumentText, pdfWithoutText } from "../native/documents"

// Run one bounded job, entirely from bytes. No browser, Office automation,
// embedded executables, hyperlink navigation, macros or formula evaluation.
globalThis.fetch = async () => { throw Error("offline") }
const { data, ext }: { data: Uint8Array; ext: string } = workerData
class DocumentError extends Error {}
const lines: string[] = []
let written = 0
const clean = (value: string) => value.replace(/\s+/g, " ").trim()
function append(location: string, value: string) {
  const text = clean(value)
  if (!text) return
  const line = "【" + clean(location) + "】" + text
  written += Buffer.byteLength(line) + 1
  if (written > 1024 * 1024) throw new DocumentError("解析结果超过 1 MiB，请拆分文件后重试。")
  lines.push(line)
}

// Emit self-contained rows so a quote on a later sheet never loses its units
// or column context. Preserve the original coordinates across sparse cells.
function table(name: string) {
  let headings: string[] | undefined
  return (row: number, values: string[]) => {
    if (values.length > 512 || row > 100000)
      throw new DocumentError("表格超过 512 列或 10 万行，请缩小范围。")
    const cells = values.map(clean)
    const columns = cells.flatMap((value, index) => value ? [index] : [])
    if (!columns.length) {
      headings = undefined
      return
    }
    const first = utils.encode_col(columns[0]) + row
    const last = utils.encode_col(columns[columns.length - 1]) + row
    append(name + " " + first + (last === first ? "" : ":" + last),
      columns.map(i => (headings?.[i] || utils.encode_col(i)) + "=" + cells[i]).join(" | "))
    if (!headings && columns.length > 1 && columns.every(i => !/^[+-]?[\d,.]+%?$/.test(cells[i]))) {
      headings = cells.map(h => h.length <= 80 && cells.indexOf(h) === cells.lastIndexOf(h) ? h : "")
    }
  }
}

function csv() {
  const text = decodeDocumentText(data)
  const first = text.split(/\r?\n/, 1)[0].replace(/"(?:[^"]|"")*"/g, "")
  const delimiter = [",", "\t", ";"].sort((a, b) => first.split(b).length - first.split(a).length)[0]
  const out = table("CSV")
  let row = 0
  parse(text, {
    delimiter, max_record_size: 65536, relax_column_count: true,
    on_record: (cells: string[]) => {
      out(++row, cells)
      return null
    },
  })
}

// Reject expansion bombs before inflating. Keep only the static XML parts
// needed by the readers, and never write archive entries to disk.
function officeXML(word: boolean) {
  let total = 0
  const seen = new Set<string>()
  const parts = unzipSync(data, {
    filter: ({ name, compression, size, originalSize }) => {
      // Stored ZIP members are copied using size, whereas deflated members
      // allocate originalSize. Bound both before the decoder allocates either.
      if (!Number.isSafeInteger(size) || size < 0 || size > data.byteLength ||
          !Number.isSafeInteger(originalSize) || originalSize < 0 ||
          (compression === 0 && size !== originalSize))
        throw new DocumentError("Office 文件条目大小无效，请重新保存文档。")
      if (seen.size >= 2048 || seen.has(name) || /(^|\/)\.\.?(\/|$)|^\/|[\\:\0]/.test(name))
        throw new DocumentError("Office 文件结构无效或包含过多条目。")
      seen.add(name)
      if (/vbaProject\.bin$/i.test(name)) throw new DocumentError("请先将含宏文档另存为不含宏的副本。")
      if (word ? name !== "word/document.xml" : !/\.(xml|rels)$/i.test(name)) return false
      const cost = Math.max(size, originalSize)
      total += cost
      if (!Number.isSafeInteger(total) || cost > 16 * 1024 * 1024 || total > 32 * 1024 * 1024)
        throw new DocumentError("Office 文档解压后过大，请拆分文件。")
      return true
    },
  })
  if (!parts[word ? "word/document.xml" : "xl/workbook.xml"]) throw Error("invalid Office document")
  return parts
}

function excel() {
  const bytes = ext === "xlsx" ? zipSync(officeXML(false), { level: 0 }) : data
  const book = read(bytes, {
    type: "array", cellStyles: true, cellHTML: false, cellFormula: false,
    bookVBA: false, bookFiles: false, nodim: true,
  })
  if (book.SheetNames.length > 100) throw new DocumentError("工作表过多，请选择最多 100 个工作表。")
  book.SheetNames.forEach((name, index) => {
    if (book.Workbook?.Sheets?.[index]?.Hidden) return
    const sheet = book.Sheets[name]
    if (!sheet) throw Error("missing worksheet")
    const rows = new Map<number, string[]>()
    for (const key of Object.keys(sheet)) {
      if (!/^[A-Z]+[1-9]\d*$/.test(key)) continue
      const { r, c } = utils.decode_cell(key)
      if (sheet["!rows"]?.[r]?.hidden || sheet["!cols"]?.[c]?.hidden) continue
      const cell = sheet[key]
      if (cell.v == null || cell.t === "z" || cell.t === "e") continue
      if (r >= 100000 || c >= 512) throw new DocumentError("表格超过 512 列或 10 万行，请缩小范围。")
      const row = rows.get(r) ?? []
      row[c] = cell.w ?? String(cell.v)
      rows.set(r, row)
    }
    const out = table(name)
    let previous = -1
    for (const r of [...rows.keys()].sort((a, b) => a - b)) {
      if (r > previous + 1) out(r, [])
      out(r + 1, rows.get(r)!)
      previous = r
    }
  })
}

function word() {
  const xml = decodeDocumentText(officeXML(true)["word/document.xml"])
  const parser = new SaxesParser({ xmlns: true })
  let paragraph = "", position = 0, tableIndex = 0, row = 0, column = 0
  let out: ReturnType<typeof table> | undefined
  let cells: string[] = []
  let text = false, hidden = false, deletion = 0
  const wordNS = (uri: string) => uri === "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
    || uri === "http://purl.oclc.org/ooxml/wordprocessingml/main"
  parser.on("doctype", () => { throw Error("DTD") })
  parser.on("opentag", ({ local, uri }) => {
    if (!wordNS(uri)) return
    if (local === "del" || local === "moveFrom") deletion++
    if (deletion) return
    if (local === "r") hidden = false
    if (local === "vanish") hidden = true
    if (local === "t") text = !hidden
    if (local === "tab" || local === "br") paragraph += " "
    if (local === "tbl") {
      if (out) throw new DocumentError("暂不支持嵌套表格，请展平 Word 表格后重试。")
      out = table("表 " + ++tableIndex)
      row = 0
    }
    if (local === "tr") { cells = []; column = 0 }
    if (local === "tc") cells[column] = ""
  })
  parser.on("text", value => { if (text && !deletion) paragraph += value })
  parser.on("closetag", ({ local, uri }) => {
    if (!wordNS(uri)) return
    if (local === "del" || local === "moveFrom") { deletion--; return }
    if (deletion) return
    if (local === "t") text = false
    if (local === "p") {
      if (out) cells[column] += paragraph + " "
      else append("段落 " + ++position, paragraph)
      paragraph = ""
    }
    if (local === "tc") column++
    if (local === "tr") out?.(++row, cells)
    if (local === "tbl") out = undefined
  })
  parser.write(xml).close()
}

async function pdf() {
  const doc = await getDocumentProxy(data, {
    useWorkerFetch: false, useWasm: false, stopAtErrors: true, disableFontFace: true,
    useSystemFonts: false, disableAutoFetch: true, disableStream: true, disableRange: true, verbosity: 0,
  })
  try {
    if (doc.numPages > 300) throw new DocumentError("PDF 超过 300 页，请拆分后重试。")
    for (let n = 1; n <= doc.numPages; n++) {
      const page = await doc.getPage(n)
      const { items } = await page.getTextContent()
      let line = ""
      for (const item of items) {
        if (!("str" in item)) continue
        line += item.str
        if (item.hasEOL) {
          append("第 " + n + " 页", line)
          line = ""
        }
      }
      append("第 " + n + " 页", line)
      page.cleanup()
    }
    if (!lines.length) throw new DocumentError(pdfWithoutText)
  } finally {
    await doc.loadingTask.destroy()
  }
}

async function processFile() {
  if ((ext === "doc" || ext === "xls") && !Buffer.from(data).subarray(0, 8).equals(
    Buffer.from("d0cf11e0a1b11ae1", "hex"))) throw Error("not a compound file")
  if (ext === "pdf" && !Buffer.from(data).subarray(0, 5).equals(Buffer.from("%PDF-"))) throw Error("invalid PDF")
  switch (ext) {
    case "csv": csv(); break
    case "xls": case "xlsx": excel(); break
    case "docx": word(); break
    case "doc": {
      const Extractor = require("word-extractor")
      const file = await new Extractor().extract(Buffer.from(data))
      const paragraphs: string[] = file.getBody({ filterUnicode: false }).split(/\r\n?|\n/)
      paragraphs.forEach((value, i) => append("段落 " + (i + 1), value))
      break
    }
    case "pdf": await pdf(); break
    default: throw Error("unsupported type")
  }
  return lines.join("\n")
}

processFile().then(
  text => parentPort!.postMessage({ text }),
  error => parentPort!.postMessage({ error: error instanceof DocumentError ? error.message :
    "无法解析文件。请确认文件未加密、内容与扩展名一致，且文件没有损坏。" }),
)
