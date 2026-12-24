import React, { useState } from "react"
import type { Board, Snapshot } from "../../../shared/desktop"
import { candidates, type PlanOffer, type PlanSelection } from "../../../shared/workPlan"
import { Sheet } from "../../shell/centaurus"
import "./planDialog.css"

type Props = {
  offer: PlanOffer
  state: Snapshot
  board: Board
  busy: boolean
  message: string
  close: () => void
  submit: (selection: PlanSelection) => void
}

const toggle = (ids: number[], id: number, checked: boolean) =>
  checked ? [...ids, id] : ids.filter(value => value !== id)
const scope = (query: string) => query === "*" ? "手动选择" : "匹配「" + query + "」"

export function PlanDialog(props: Props) {
  const { offer, board, busy, close } = props
  return <Sheet title="核对工作计划" close={() => { if (!busy) close() }}>
    <PlanChoices key={offer.token + "/" + board.id + "/" + board.revision} {...props}/>
  </Sheet>
}

function PlanChoices({ offer, state, board, busy, message, close, submit }: Props) {
  const { plan, token } = offer
  const inspect = plan.action === "inspect"
  const { files: matches, knowledge } = candidates(state, board.id, plan)
  const files = matches.filter(f => f.id !== offer.asset)
  const [inputs, setInputs] = useState<number[]>([])
  const [atoms, setAtoms] = useState<number[]>([])
  const parents = new Map(knowledge.map(a => [a.id, a.name]))
  const missing = knowledge.filter(a => atoms.includes(a.id) && a.requires !== null && !atoms.includes(a.requires))
  const stale = inputs.some(id => !files.some(f => f.id === id)) || atoms.some(id => !parents.has(id))
  const ready = !busy && !stale && inputs.length > 0 && inputs.length <= 8 && !missing.length &&
    (plan.knowledge === null ? !atoms.length : atoms.length > 0 && atoms.length <= 6)

  return <div className="wp-pick">
    <div className="wp-objective">
      <small>{inspect ? "资料检查插件" : "资料报告"} · 画布「<bdi>{board.name}</bdi>」</small>
      <h3><bdi>{plan.title}</bdi></h3>
      {inspect
        ? "只读取所选资料的元数据，核对大小、版本和重复内容。检查结果将保存到本机，并可能加入当前画布。"
        : "在本机生成报告，每份资料只摘录前 320 个字符。" + (plan.knowledge !== null ? "报告将附上你选中的知识。" : "")}
      {plan.draft&&<p>验收后可另行授权本机写稿。建议目标为「<bdi>{plan.draft}</bdi>」，启动前可修改。</p>}
    </div>
    <fieldset disabled={busy}>
      <legend>{inspect ? "画布资料" : "画布文本资料"} <small>已选 {inputs.length} / 8</small></legend>
      <small>{scope(plan.materials)} · 至少选 1 份</small>
      {files.length ? <div className="wp-options">
        {files.map(f => <label key={f.id} title={f.name}>
          <input type="checkbox" aria-label={f.name} checked={inputs.includes(f.id)}
            disabled={inputs.length >= 8 && !inputs.includes(f.id)}
            onChange={e => setInputs(toggle(inputs, f.id, e.target.checked))}/>
          <bdi>{f.name}</bdi>
          <small>v{f.version} · #{f.id}</small>
        </label>)}
      </div> : <p>当前画布没有匹配的{inspect ? "资料" : "文本资料"}。请先将所需资料加入画布，或调整目标重新规划。</p>}
    </fieldset>
    {plan.knowledge !== null && <fieldset disabled={busy}>
      <legend>已确认知识 <small>已选 {atoms.length} / 6</small></legend>
      <small>{scope(plan.knowledge)} · 至少选 1 条</small>
      {knowledge.length ? <div className="wp-options">
        {knowledge.map(a => {
          const unavailable = a.requires !== null && !parents.has(a.requires)
          return <label key={a.id} title={a.body}>
            <input type="checkbox" aria-label={a.name} checked={atoms.includes(a.id)}
              disabled={unavailable || (atoms.length >= 6 && !atoms.includes(a.id))}
              onChange={e => setAtoms(toggle(atoms, a.id, e.target.checked))}/>
            <span><bdi>{a.name}</bdi>
              {a.requires !== null && <small>{unavailable ? "前置知识不在本次可选范围内" :
                <>需同时勾选「<bdi>{parents.get(a.requires)}</bdi>」</>}</small>}
            </span>
            <small>v{a.version} · K{a.id}</small>
          </label>
        })}
      </div> : <p>没有匹配的有效知识。请在当前画布的知识库中核对名称、别名和审核状态，或调整目标重新规划。</p>}
    </fieldset>}
    {stale ? <div role="alert">可选内容已变化，请关闭并重新核对计划。</div>
      : !!missing.length && <div role="status">请同时勾选所需的前置知识，或取消依赖它的选项。</div>}
    {message && <div role="alert">{message}</div>}
    <div className="wp-actions">
      <small>还需在系统窗口授权。资料不外发，结果由你验收。</small>
      <button disabled={busy} onClick={close}>取消</button>
      <button className="primary" disabled={!ready} onClick={() => {
        if (ready) submit({ token, board: board.id, revision: board.revision, inputs, atoms })
      }}>核对并执行</button>
    </div>
  </div>
}
