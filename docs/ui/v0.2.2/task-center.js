// 驾驶舱只使用本页合成数据，与 Bot 共用导航、主题和图标。
const taskCenter = (() => {
  const groups = {all:"全部",attention:"需关注",review:"待验收",active:"进行中",ended:"已结束"}
  const rows = [
    {id:"plan", slot:0, title:"检查发布分支的接口变更", project:"Centaurus", group:"attention", status:"待授权", mode:"coding",
      meta:"技术架构师 · 已保存的计划", hint:"计划新增了一个源码快照，请核对读取范围。", time:"今天 10:35",
      action:"核对计划", heading:"核对本次读取范围", body:"原计划只包含接口说明。现在还需要读取发布分支的源码快照 S4，比对公开接口。未授权前保持暂停。",
      steps:["已保存只读检查计划","等待核对源码快照 S4","授权后才能开始比对"]},
    {id:"brief", title:"整理产品体验会的反馈与改进建议", project:"产品体验会", group:"review", status:"待验收",
      meta:"产品经理 · 体验会画布", board:"体验会画布", hint:"已生成反馈摘要和下一轮验证清单。", time:"今天 10:12",
      action:"查看成果", heading:"体验会反馈摘要 · v1", body:"参与者很快找到了新对话，但找回上周的成果花费了更多时间。",
      second:"请参与者筛选所属项目、查找一项已通过的任务并打开原成果，记录耗时与遇到的困难。",
      steps:["汇总访谈摘录","按使用场景归类","生成反馈摘要与验证清单"], evidence:"访谈摘录 v2 · 第 3、5 段。两份成果一起验收。"},
    {id:"audit", slot:0, title:"复查架构文档与代码的差异", project:"Centaurus", group:"active", status:"执行中", mode:"coding",
      meta:"技术架构师 · 每周例行", hint:"技术架构师 · 已完成 2 / 4 步，正在比对依赖关系。", time:"今天 09:00", action:"查看进度",
      heading:"正在比对依赖关系", body:"本次使用文档 D3 和源码 S4。仅核对已授权的版本，未申请写入。",
      steps:["已核对文档版本","已读取源码索引","正在比对依赖关系","等待汇总差异与证据"]},
    {id:"fair", title:"校园科学展筹备清单", project:"活动筹备", group:"ended", status:"已通过",
      meta:"个人对话", session:true, time:"昨天 16:04", action:"查看成果", heading:"科学展筹备清单 · v1", body:"确认展位和展品登记，检查用电，安排讲解轮班，准备观众反馈表。",
      steps:["提取五项筹备工作","生成清单","用户已验收"]},
    {id:"books", title:"社区图书交换会筹备清单", project:"活动筹备", group:"ended", status:"已通过",
      meta:"原画布已移除", detached:true, time:"昨天 15:49", action:"查看成果", heading:"交换会筹备清单 · v1",
      body:"确认场地，登记交换图书，分类陈列，组织现场交换，清点未交换的图书。画布已移除，保留原有交付。",
      steps:["已保存清单","用户已验收"]},
    {id:"event", title:"产品体验会现场分工", project:"产品体验会", group:"ended", status:"部分通过",
      meta:"产品经理 · 体验会画布", board:"体验会画布", time:"昨天 15:07", action:"查看结论", heading:"已收下签到表 · v1",
      body:"签到表已通过。演示分工缺少答疑人，暂未采用。",steps:["生成签到表和演示分工","用户仅收下签到表"]},
    {id:"report", title:"架构一致性检查", project:"Centaurus", group:"ended", status:"已通过", mode:"coding",
      meta:"技术架构师 v1 · 手动委托 · A-17", session:true, time:"周一 09:30", action:"查看成果", heading:"架构一致性报告 · v1",
      body:"恢复流程缺少重复提交检查，状态表名称与源码不一致。", steps:["读取三份快照","定位差异","用户已验收"]}
  ]
  const filter = {group:"all",scope:"all",mode:"all",query:""}
  const scopes = {all:"全部项目与画布",centaurus:"Centaurus",events:"活动筹备",product:"产品体验会",sessions:"仅对话任务",board:"画布 · 体验会",detached:"原画布已移除"}
  const modes = {all:"全部类型",work:"文档与整理",coding:"代码检查"}
  const options = (items,value) => Object.entries(items).map(([key,label]) =>
    `<option value="${key}"${value===key?" selected":""}>${label}</option>`).join("")
  let position = 0, origin = ""
  function reset(){
    Object.assign(filter,{scope:"all",mode:"all",group:"all",query:""})
    position=0
    origin=""
  }
  function view(){
    return '<section class="tc" aria-label="驾驶舱"></section>'
  }
  function matches(r){
    const scope = filter.scope
    const within = scope==="all" || (scope==="sessions" ? !!r.session :
      scope==="board" ? !!r.board : scope==="detached" ? r.detached : r.project===scopes[scope])
    return within && (filter.mode==="all" || (r.mode||"work")===filter.mode)
      && r.title.toLowerCase().includes(filter.query.trim().toLowerCase())
  }
  const badge = r => `<span class="tc-state ${r.group}${r.status==="已通过"?" passed":""}">${r.status}</span>`
  const line = r => `<a class="tc-line" href="#tasks/${r.id}">
    <span class="tc-icon">${svg(r.mode==="coding"?"console":"file")}</span>
    <span class="tc-info"><b>${r.title}</b><small>${r.project} · ${r.group==="ended"?r.meta:r.hint}</small></span>
    ${badge(r)}<span class="tc-extra"${r.group==="ended"?' title="创建时间"':""}>${r.group==="ended"?r.time:r.action}</span>${svg("arrow")}</a>`
  function update(){
    const scopeRows = rows.filter(matches)
    const visible = scopeRows.filter(r=>filter.group==="all" || r.group===filter.group)
    const tabs = $(".tc-tabs")
    const previous = tabs.contains(document.activeElement) ? document.activeElement.dataset.group : null
    tabs.innerHTML = Object.entries(groups).map(([key,label])=>
      `<button data-group="${key}" aria-pressed="${key===filter.group}">${label}<span>${key==="all"?scopeRows.length:scopeRows.filter(r=>r.group===key).length}</span></button>`).join("")
    if(previous) tabs.querySelector('[data-group="'+previous+'"]').focus({preventScroll:true})
    const area = $(".tc-results")
    const parts = filter.group==="all" ? [["需要你处理",["attention","review"]],["进行中",["active"]],["已结束",["ended"]]]
      : [["",[filter.group]]]
    area.innerHTML = parts.map(([label,keys])=>{
      const group = visible.filter(r=>keys.includes(r.group))
      return group.length ? `<section>${label?"<h2>"+label+"</h2>":""}${group.map(line).join("")}</section>` : ""
    }).join("") || '<div class="tc-empty">当前筛选下没有任务<button class="text" data-clear>清除筛选</button></div>'
    $("#tc-clear").hidden = !visible.length || (filter.group==="all" && filter.mode==="all" && filter.scope==="all" && !filter.query)
    $("#tc-count").textContent = "共 "+visible.length+" 条"
  }
  function list(root){
    root.innerHTML = `<div class="tc-title">
      <select id="tc-scope" aria-label="任务范围">${options(scopes,filter.scope)}</select>
      <label>${svg("search")}<input type="search" aria-label="按任务标题搜索" placeholder="搜索任务标题" maxlength="48"></label>
      <select id="tc-mode" aria-label="任务类型">${options(modes,filter.mode)}</select></div>
      <div class="tc-filter"><div class="tc-tabs" role="group" aria-label="任务状态"></div>
        <button class="text" id="tc-clear" data-clear>清除筛选</button><small role="status" id="tc-count"></small></div>
      <div class="tc-results"></div>`
    const input = root.querySelector("input")
    input.value = filter.query
    input.oninput = ()=>{filter.query=input.value;update()}
    $("#tc-scope").onchange = e=>{filter.scope=e.target.value;update()}
    $("#tc-mode").onchange = e=>{filter.mode=e.target.value;update()}
    root.onclick = e=>{
      const tab = e.target.closest("[data-group]")
      if(tab){filter.group=tab.dataset.group;update()}
      if(e.target.closest("[data-clear]")){
        reset()
        list(root)
        root.querySelector("input").focus()
      }
      const item = e.target.closest(".tc-line")
      if(item){origin=item.hash;position=$("main").scrollTop}
    }
    update()
    const last = [...root.querySelectorAll(".tc-line")].find(a=>a.hash===origin)
    if(last){
      $("main").scrollTop=position
      last.focus({preventScroll:true})
    }else if(origin) root.querySelector('[aria-pressed=true]').focus({preventScroll:true})
    origin=""
  }
  function detail(root,r){
    const expanded = r.group==="attention" || r.group==="active"
    root.innerHTML = `<article class="tc-detail">
      <a class="tc-back" href="#tasks">${svg("arrow")}驾驶舱</a>
      <div class="row"><h1>${r.title}</h1>${badge(r)}</div>
      <p class="tc-meta">${r.project} · ${r.meta} · ${r.packet?r.time:"创建于"+r.time}</p>
      <h2>${r.heading}</h2><p>${r.body}</p>
      ${r.packet?`<h2>风险</h2><p>${r.risk}</p>`:""}
      ${r.second?`<h2>${r.packet?"验收样例 · 尚未实测":"下一轮验证清单 · v1"}</h2><p>${r.second}</p>`:""}
      ${r.packet?`<details><summary>交接原文 · 愿景 r${r.packet.revision}</summary>
        <p id="co-copy"></p><p>已排除方案 · ${r.packet.excluded}</p>
        <p>待确认 · ${r.question}</p><a href="#chat/chief">回到 AI Chief 对话</a></details>`:""}
      ${r.id==="report"?`<details open><summary>交付核对 · A-17</summary>${workQuality.report()}</details>`:""}
      ${r.evidence?`<details><summary>核对依据</summary><p>${r.evidence}</p></details>`:""}
      <details ${expanded?"open":""}><summary>执行过程</summary><ol>${r.steps.map(step=>"<li>"+step+"</li>").join("")}</ol></details>
      ${r.id==="report"?'<a class="btn primary" href="#handoff">查看报告与复用选项</a>':""}
      ${r.group==="review"?'<div class="row"><button class="outline" data-decision="rejected">不满意</button><button class="primary" data-decision="accepted">满意，收下结果</button></div><small>仅演示验收，刷新后重置。</small>':""}
      ${r.group==="attention"?'<small>仅演示核对范围。实际授权须回到原任务的计划页单独确认。</small>':""}
      </article>`
    if(r.packet)root.querySelector("#co-copy").textContent=r.packet.vision
    root.onclick = e=>{
      const choice = e.target.closest("[data-decision]")
      if(!choice||r.group!=="review")return
      const accepted = choice.dataset.decision==="accepted"
      r.group="ended"
      r.status=accepted?"已通过":"未采用"
      if(accepted){r.flash=performance.now()+3000;setTimeout(paintBots,3005)}
      paintBots()
      r.action="查看结论"
      r.steps.push("样例验收结果 · "+r.status)
      detail(root,r)
      notify("已更新样例 · "+r.status)
    }
  }
  function mount(key){
    const root=$(".tc"), task=rows.find(r=>r.id===key)
    if(task)detail(root,task)
    else if(key)root.innerHTML='<div class="tc-empty">无法定位该样例。<a href="#tasks">返回驾驶舱</a></div>'
    else list(root)
  }
  function claim(item){
    const existing=rows.find(r=>r.occurrence===item.key)
    if(existing)return existing.id
    const id="A-"+(18+rows.filter(r=>r.occurrence).length)
    rows.unshift({
      id, slot:0, occurrence:item.key, title:"比对资料更新 · "+id, project:"Centaurus", group:"review", status:"待验收", mode:"coding",
      meta:"技术架构师 v"+item.version+" · 例行 "+item.key, time:"本次模拟", action:"查看成果",
      hint:"例行 "+item.key+" · 已比对两份样例快照，请核对结果。",
      heading:"比对结果 · 样例", body:"源码 S4 与文档 D3 已对照。未修改文件或调用模型。",
      evidence:"文档 D3 第 3 节允许空值，源码 S4 第 21 行改为必填。请核对是否保留旧接口兼容性。",
      steps:["核准发生记录 "+item.key,"建立任务 "+id,"只读比对两份样例快照"]
    })
    return id
  }
  function botWork(project){
    return rows.filter(r=>r.project===project&&r.slot!==undefined&&(r.group!=="ended"||r.flash>performance.now()))
      .map(r=>({slot:r.slot,state:r.group==="ended"?"done":r.group==="active"?"running":"review",
        title:r.title,note:r.status+" · "+(r.group==="ended"?r.heading:r.hint),view:()=>{location.hash="tasks/"+r.id}}))
  }
  const review = () => rows.find(r=>r.id==="C-01")
  function addReview(row){
    if(!review())rows.unshift({...row,id:"C-01"})
  }
  return {view,mount,reset,claim,botWork,review,addReview}
})()
