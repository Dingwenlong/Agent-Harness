import {uiLocale} from "../../../shared/uiLocale"
import React, { useEffect, useLayoutEffect, useRef, useState } from "react"
import { FileCode2 } from "lucide-react"
import type { Asset, Atom, EditRange } from "../../../shared/desktop"

function invalidPart(name: string) {
  return (
    !/^[\p{Alphabetic}\p{N} ._()+-]+$/u.test(name) ||
    name.trim() !== name ||
    name.endsWith(".") ||
    /^(\.git$|(?:con|nul|aux|prn|com[\d¹²³]|lpt[\d¹²³]) *(?:\.|$))/i.test(name) ||
    new TextEncoder().encode(name).length > 255
  )
}

function sourceWarning(a: Asset, project: boolean) {
  if (a.origin === "output") return "请使用源码或笔记作为基线，不能直接修改任务成果。"
  if (a.excerpt === null || !a.size) return "请选中一份非空的文本源码。"
  if (project && a.size > 128 * 1024) return "文件超过 128 KiB，请选择较小的源码文件。"
  if (!project && a.size > 2048) return "文件超过 2,048 字节。请切换到多行 / 多文件。"
  if (project) {
    if (Array.from(a.name).length > 255 || a.name.split("/").some((p) => p.startsWith(".") || invalidPart(p)))
      return "请使用有效的项目相对路径，最多 255 个字符，不包含隐藏目录或文件。"
  } else if (invalidPart(a.name)) {
    return "单行模式仅支持简单文件名。项目相对路径请切换到多行 / 多文件。"
  }
  return ""
}

type Snapshot = { text: string; lines: string[] }
type Selection = EditRange & { editable: boolean }
export type ProjectSeed = { goal: string; ranges: Selection[] }
type SourceState = {
  problem?: string
  loading?: boolean
  preview?: React.ReactNode
  targets?: EditRange[]
}

async function readSource(id: number): Promise<Snapshot> {
  const raw = await window.harness.read(id)
  const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(
    Uint8Array.from(atob(raw), (c) => c.charCodeAt(0)),
  )
  return { text, lines: text.replace(/\r?\n$/, "").split(/\r?\n/) }
}

function textWarning({ lines, text }: Snapshot, project: boolean) {
  if (!text.trim()) return "请选中非空的文本源码。"
  if (project && lines.length > 5000) return "超过 5,000 行，请选取较短的源码。"
  if (!project && lines.length > 80) return "超过 80 行，请切换到多行 / 多文件。"
  if (
    text.includes("<|") ||
    /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069]/.test(text) ||
    lines.some((line) => /\r/.test(line) || /^\s*(?:~~~|```|<<<<<<<|=======|>>>>>>>)/.test(line))
  )
    return "请移除代码围栏、冲突标记和特殊控制字符，仅保留源码。"
  return ""
}

function selectionWarning(files: Asset[], project: boolean) {
  if (!files.length) return "单行修改请只选中一份源码或笔记。跨文件修改可按住 Shift 多选。"
  if (files.length > 4) return "一次最多可选 4 份源码，包含只读参考。"
  const names = new Set<string>()
  for (const a of files) {
    const key = a.name.toLowerCase()
    if (names.has(key)) return "不能选择同名文件，文件名不区分大小写。"
    names.add(key)
    const problem = sourceWarning(a, project)
    if (problem) return a.name + " · " + problem
  }
  if (project && Array.from(names).some((p) => Array.from(names).some((n) => n.startsWith(p + "/"))))
    return "所选路径存在文件与目录同名冲突。"
  return ""
}

// The daemon serializes exactly these fields for its combined context budget.
function contextSize(files: Asset[], snapshots: Snapshot[], knowledge: Atom[]) {
  const context = {
    资料: files.map(({ name, version }, i) => ({ name, version, text: snapshots[i].text })),
    知识: knowledge.map(({ name, version, body }) => ({ name, version, text: body })),
  }
  return new TextEncoder().encode(JSON.stringify(context)).length
}

export function fileRole(targets: EditRange[], id: number) {
  const target = targets.find((t) => t.id === id)
  if (!target) return "只读参考"
  const { start, end } = target
  return "修改 L" + start + (start === end ? "" : "–" + end)
}

// Read at most four pinned assets. Never reuse a response for a different input order.
export function useCodeSource(
  files: Asset[], project: boolean, knowledge: Atom[], seed?: ProjectSeed,
): SourceState {
  const problem = selectionWarning(files, project)
  const key = problem ? "" : files.map((a) => a.id).join(",")
  const [snapshot, set] = useState<{ key: string; data?: Snapshot[] }>()
  const [changes, update] = useState<Record<number, Selection>>(() =>
    Object.fromEntries((seed?.ranges ?? []).map((r) => [r.id, r])),
  )
  useEffect(() => {
    if (!key) return
    let active = true
    Promise.all(key.split(",").map((id) => readSource(Number(id))))
      .then((data) => {
        if (active) set({ key, data })
      })
      .catch(() => {
        if (active) set({ key })
      })
    return () => {
      active = false
    }
  }, [key])

  if (problem) return { problem }
  if (snapshot?.key !== key) return { loading: true }
  const data = snapshot.data
  if (!data) return { problem: "读取失败，请重新选中源码。" }
  for (const [i, source] of data.entries()) {
    const error = textWarning(source, project)
    if (error) return { problem: files[i].name + " · " + error }
  }
  const windowed = project && data.some((s, i) => files[i].size > 2048 || s.lines.length > 80)
  const size = windowed ? 0 : contextSize(files, data, knowledge)
  const budgetError = size > 6000 ? "源码与知识合计超过 6,000 字节，请减少选中文件或知识。" : ""
  if (!project) {
    return {
      preview: <SourcePreview asset={files[0]} lines={data[0].lines} />,
      problem: budgetError,
    }
  }

  const ranges = files.map(({ id }, i) =>
    changes[id] ?? {
      id,
      editable: true,
      start: 1,
      end: Math.min(data[i].lines.length, Math.floor(12 / files.length)),
    },
  )
  const targets = ranges.filter((r) => r.editable).map(({ id, start, end }) => ({ id, start, end }))
  const total = targets.reduce((n, t) => n + Math.max(0, t.end - t.start + 1), 0)
  function rangeWarning(sources: Snapshot[]) {
    if (!targets.length) return "请至少选择一份要修改的文件。"
    for (const [i, { editable, start, end }] of ranges.entries()) {
      if (!editable) continue
      const { lines } = sources[i]
      if (!Number.isInteger(start) || !Number.isInteger(end) || start < 1 || end < start || end > lines.length)
        return files[i].name + " · 起止行必须在文件内，且结束行不能小于起始行。"
      if (lines.slice(start - 1, end).every((line) => !line.trim()))
        return files[i].name + " · 修改范围不能只包含空行。"
    }
    if (total > 12) return "修改范围合计不能超过 12 行。可缩小范围，或把部分文件设为只读参考。"
    return ""
  }

  return {
    targets,
    problem: rangeWarning(data) || budgetError,
    preview: (
      <>
        <div className="row spread project-tally">
          <b>修改范围</b>
          <span>已选 {total} / 12 行 · {windowed ? "按行截取上下文" : size.toLocaleString(uiLocale()) + " / 6,000 字节"}</span>
        </div>
        {windowed && (
          <p className="k-desc">本机按修改行及周边源码核算上下文，含参考与知识共 6,000 字节。修改行必须完整放入。</p>
        )}
        <div className="project-sources">
          {files.map((f, i) => (
            <SourcePreview
              key={f.id}
              asset={f}
              lines={data[i].lines}
              range={ranges[i]}
              change={(values) => update((old) => ({
                ...old, [f.id]: { ...ranges[i], ...values },
              }))}
            />
          ))}
        </div>
      </>
    ),
  }
}

function SourcePreview({
  asset,
  lines,
  range,
  change,
}: {
  asset: Asset
  lines: string[]
  range?: Selection
  change?: (values: Partial<Selection>) => void
}) {
  const { editable, start, end } = range ?? {}
  return (
    <div className="code-source">
      <div className="row">
        <FileCode2 size={15} />
        <b title={asset.name}>{asset.name}</b>
        <span>v{asset.version} · {lines.length} 行 · {asset.size} 字节</span>
      </div>
      {range && change && (
        <div className="project-range">
          <select
            aria-label={asset.name + " 处理方式"}
            value={editable ? "edit" : "reference"}
            onChange={(e) => change({ editable: e.target.value === "edit" })}
          >
            <option value="edit">修改</option>
            <option value="reference">只读参考</option>
          </select>
          {editable ? (
            <>
              第
              <input type="number" min={1} max={lines.length} aria-label={asset.name + " 起始行"}
                value={start || ""} onChange={(e) => change({ start: Number(e.target.value) })} />
              至
              <input type="number" min={1} max={lines.length} aria-label={asset.name + " 结束行"}
                value={end || ""} onChange={(e) => change({ end: Number(e.target.value) })} />
              行
            </>
          ) : <span>只提供上下文，不生成改动</span>}
        </div>
      )}
      <SourceLines
        label={range ? asset.name + " 源码基线" : "源码基线"}
        lines={lines}
        start={start}
        end={end}
        highlight={editable}
      />
    </div>
  )
}

// Keep a page on either side of the viewport for smooth scrolling through large files.
const page = 64
const lineHeight = 22
export function SourceLines({
  label, lines, start, end, highlight, className,
}: {
  label: string
  lines: string[]
  start?: number
  end?: number
  highlight?: boolean
  className?: string
}) {
  const pre = useRef<HTMLPreElement>(null)
  const [offset, setOffset] = useState(0)
  const long = lines.length > page * 3
  const first = long ? Math.min(offset, lines.length - page) : 0
  const last = Math.min(lines.length, first + page * 3)
  useLayoutEffect(() => {
    if (!pre.current || !start || start < 1 || start > lines.length) return
    pre.current.scrollTop = (start - 1) * lineHeight
  }, [start, lines])
  return (
    <pre ref={pre} tabIndex={0} aria-label={label} className={className}
      onScroll={long ? (e) => {
        const visiblePage = Math.floor(e.currentTarget.scrollTop / lineHeight / page)
        setOffset(Math.max(0, visiblePage - 1) * page)
      } : undefined}
    >
      {first > 0 && <span style={{ display: "block", height: first * lineHeight }} />}
      {lines.slice(first, last).map((line, i) => {
        const n = first + i + 1
        return (
          <code key={n} data-line={n} style={start !== undefined ? { lineHeight: lineHeight + "px" } : undefined}
            className={highlight && start && end && start <= n && n <= end ? "in-range" : ""}>
            {line}{"\n"}
          </code>
        )
      })}
      {last < lines.length && <span style={{ display: "block", height: (lines.length - last) * lineHeight }} />}
    </pre>
  )
}
