import React from "react"
import { AlertCircle, CheckCircle2, Plus, X } from "lucide-react"
import type { Asset, ChiefRun, Probe, ProbeReport, ProbeValue } from "../../../shared/desktop"
import "./probes.css"

export type ProbeRow = { file: number; symbol: string; args: string; expected: string }

function unsupported(files: Asset[]) {
  const names = files.map((f) => f.name.toLowerCase())
  if (!files.length || files.some((f, i) => !/\.[jt]s$/.test(f.name) || names[i].endsWith(".d.ts")))
    return "请只选择 .js 或 .ts 源码，不含 .d.ts 声明文件。"
  if (new Set(names.map((n) => n.slice(0, -3))).size !== names.length)
    return "无法区分同一路径下仅扩展名不同的模块，请移除其中一份。"
  return ""
}

function scalar(v: unknown): v is ProbeValue {
  return v === null || typeof v === "boolean" ||
    (typeof v === "number" && Number.isInteger(v) && v >= -2147483648 && v <= 2147483647) ||
    (typeof v === "string" && Array.from(v).length <= 64 && !/[\p{Cc}\p{Cs}\u2028-\u202e\u2066-\u2069]|<\|/u.test(v))
}

function parse(text: string): unknown {
  try {
    return JSON.parse(text)
  } catch {
    return undefined
  }
}

// Keep unfinished JSON in the form. Only a complete, explicitly enabled suite
// can be attached to a project task. The daemon validates it independently.
export function readProbes(files: Asset[], rows: ProbeRow[]): { cases?: Probe[]; problem?: string } {
  if (!rows.length) return {}
  const problem = unsupported(files)
  if (problem) return { problem }
  if (rows.length > 4) return { problem: "一次最多验证 4 条用例。" }
  const cases: Probe[] = []
  const seen = new Set<string>()
  for (const [i, row] of rows.entries()) {
    const prefix = "用例 " + (i + 1) + " · "
    const symbol = row.symbol.trim()
    if (!files.some((f) => f.id === row.file)) return { problem: prefix + "请重新选择文件。" }
    if (!/^[a-zA-Z_$][a-zA-Z0-9_$]{0,47}$/.test(symbol) ||
        ["__proto__", "constructor", "prototype"].includes(symbol))
      return { problem: prefix + "请填写具名导出函数名，例如 getPrice，无需括号。" }
    const args = parse(row.args)
    if (!Array.isArray(args) || args.length > 4 || !args.every(scalar))
      return { problem: prefix + "参数须为 JSON 数组，最多 4 项。无参数请填 []。" }
    const expected = parse(row.expected)
    if (!scalar(expected)) return { problem: prefix + '请填写期望值，例如 6、true、null 或 "OK"。' }
    const key = JSON.stringify([row.file, symbol, args])
    if (seen.has(key)) return { problem: prefix + "同一函数的输入参数已重复。" }
    seen.add(key)
    cases.push({ file: row.file, symbol, args, expected })
  }
  return { cases }
}

export function ProbeEditor({ files, rows, change }: {
  files: Asset[]
  rows: ProbeRow[]
  change: (rows: ProbeRow[]) => void
}) {
  const problem = unsupported(files)
  const enabled = rows.length > 0
  function add() {
    const previous = rows.at(-1)
    change([...rows, {
      file: previous?.file ?? files[0].id, symbol: previous?.symbol ?? "", args: "[]", expected: "",
    }])
  }
  function update(i: number, patch: Partial<ProbeRow>) {
    change(rows.map((r, n) => n === i ? { ...r, ...patch } : r))
  }
  return (
    <div className={"probe-editor" + (enabled ? " enabled" : "")}>
      <label className="probe-toggle">
        <input type="checkbox" aria-label="启用隔离验证" checked={enabled} disabled={!!problem && !enabled}
          onChange={(e) => e.target.checked ? add() : change([])} />
        启用隔离验证
        <span>{enabled ? rows.length + " / 4 条用例" : "JS / TS · 选填"}</span>
      </label>
      {problem && <p>{problem}</p>}
      {enabled && (
        <>
          <p>仅编译所选快照。每条用例在独立的 QuickJS / Wasm 环境中对照运行原版和修改版的同步函数。无 Node、网络或本机文件访问。</p>
          {rows.map((row, i) => {
            const name = "用例 " + (i + 1)
            return (
              <div className="probe-case" key={i} role="group" aria-label={name}>
                <div className="row spread">
                  <b>{name}</b>
                  {rows.length > 1 && (
                    <button type="button" aria-label={"移除" + name}
                      onClick={() => change(rows.filter((_, n) => n !== i))}>
                      <X />
                    </button>
                  )}
                </div>
                <div className="probe-fields">
                  <label>导出文件
                    <select className="field" aria-label={name + " 文件"} value={row.file}
                      title={files.find((f) => f.id === row.file)?.name}
                      onChange={(e) => update(i, { file: Number(e.target.value) })}>
                      {files.map((f) => <option key={f.id} value={f.id}>{f.name}</option>)}
                    </select>
                  </label>
                  <label>函数名
                    <input className="field" autoFocus aria-label={name + " 函数"} value={row.symbol}
                      spellCheck={false} placeholder="getPrice" maxLength={48}
                      onChange={(e) => update(i, { symbol: e.target.value })} />
                  </label>
                  <label>参数数组
                    <input className="field" aria-label={name + " 参数"} value={row.args}
                      spellCheck={false} placeholder="[2]" maxLength={2048}
                      onChange={(e) => update(i, { args: e.target.value })} />
                  </label>
                  <label>期望返回值
                    <input className="field" aria-label={name + " 期望"} value={row.expected}
                      spellCheck={false} placeholder="3" maxLength={512}
                      onChange={(e) => update(i, { expected: e.target.value })} />
                  </label>
                </div>
              </div>
            )
          })}
          <p>按 JSON 格式填写。每个参数和返回值支持 32 位整数、布尔值、null 或最多 64 字的字符串。</p>
          {rows.length < 4 && <button type="button" className="link" onClick={add}><Plus />添加用例</button>}
        </>
      )}
    </div>
  )
}

function passed(c: Probe, result: ProbeReport["results"][number]) {
  return result.passed && result.actual === result.expected && result.expected === JSON.stringify(c.expected)
}

function complete(cases: Probe[], report?: ProbeReport): report is ProbeReport {
  return !!report && report.environment === "local-quickjs-wasm-v1" && !!report.digest &&
    !!report.baseline && !!report.build && Array.isArray(report.results) && report.results.length === cases.length &&
    report.results.every((r, i) => !!r?.actual && !!r.before && r.expected === JSON.stringify(cases[i].expected))
}

export function probeSummary(run?: ChiefRun) {
  const cases = run?.task.cases
  if (!run || !cases?.length) return ""
  const last = run.progress.history?.at(-1)
  const report = last?.verification
  if (run.state !== "delivered" || last?.disposition !== "approve" || last.failures || !complete(cases, report) ||
      report.build !== "ok" || !cases.every((c, i) => passed(c, report.results[i])))
    return "隔离验证未确认"
  return "隔离用例 " + cases.length + "/" + cases.length + " 通过 · 未运行项目全套测试"
}

function resultText(value: string) {
  if (value === "ok") return "通过"
  return value.startsWith("!") ? value.slice(1) : value
}

export function ProbeResults({ cases, report, files }: {
  cases: Probe[]
  report?: ProbeReport
  files: Asset[]
}) {
  if (!complete(cases, report)) return <p className="bad">缺少匹配的隔离验证报告，本轮结果无法确认。</p>
  const compiled = report.build === "ok"
  return (
    <div className="probe-report">
      <b>隔离验证 · QuickJS / Wasm</b>
      <p>原版编译 · {resultText(report.baseline)}</p>
      <p className={compiled ? "ok" : "bad"}>修改版编译 · {resultText(report.build)}</p>
      {cases.map((c, i) => {
        const r = report.results[i]
        const ok = compiled && passed(c, r)
        const file = files.find((f) => f.id === c.file)
        return (
          <div className="probe-result" key={i}>
            <b className={ok ? "ok" : "bad"}>
              {ok ? <CheckCircle2 size={14} /> : <AlertCircle size={14} />}
              用例 {i + 1} · {ok ? "通过" : "未通过"}
            </b>
            <span>{file?.name ?? "#" + c.file} · <code>{c.symbol}({c.args.map((a) => JSON.stringify(a)).join(", ")})</code></span>
            <div>
              <span>原版 <code>{resultText(r.before)}</code></span>
              <span>修改版 <code>{resultText(r.actual)}</code></span>
              <span>期望 <code>{r.expected}</code></span>
            </div>
          </div>
        )
      })}
      <p className="probe-digest">候选摘要 · <code>{report.digest}</code></p>
    </div>
  )
}
