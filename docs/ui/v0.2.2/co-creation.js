// 两位成员在同一项目引用同一份方法。仅在页面内演示，不采集文件或调用模型。
const coCreation = (() => {
  const method = "产品共创 v1"
  const instruction = "先弄清谁遇到了什么困难、手上有什么、怎样才算办完。复用已确认的决定，只追问会改变结果的问题。区分事实、假设和建议，指出一个可能失败的场景及更简单的做法。让用户尽早看到能判断的结果。把范围、版本承诺和执行授权分开，按实际证据说明完成程度。"
  const specialties = {
    chief:"委托拆分与优先级", architect:"架构一致性检查",
    curator:"知识冲突核对", design:"岗位设计与试跑"
  }
  const reviews = {
    start: {
      excluded:"不要求先建画布。首次使用要能直接查看摘要。",
      label:"首次使用路径",
      question:"文件更新后，旧摘要的出处怎么核对？",
      suggestion:"在已获准的当前项目中，从新对话选一份文件，摘要里的数字可以点回原文。用户需要整理资料时再加入画布。",
      risk:"如果出处只指向最新文件，更新后的数字可能和摘要对不上。",
      test:"用空白账号选择一份标有 32 人的文档，生成摘要后换成 35 人的新版。点旧摘要中的 32，仍应定位到旧版原句。"
    },
    resume: {
      excluded:"不自动重提。原任务可能仍在执行，重复请求会增加费用。",
      label:"中断恢复",
      question:"摘要生成到一半关了窗口，回来时应该看到什么？",
      suggestion:"重开对话时先找回已有任务。已完成就显示原摘要，结果未知时先查进度。",
      risk:"重新提交可能重复计费。中断期间原件也可能已撤权。",
      test:"生成中关窗再重开，只有一条任务。撤回原件权限后再次打开，不显示原文或受限摘要，也不自动重发。"
    }
  }
  const initial = "我希望第一次使用的人选一份文件就能看到摘要，点开其中的数字能回到原文。用户可以先拿到结果，再决定要不要用画布整理资料。"
  const absent = new Set()
  let withdrawn = false
  let draft = initial, focus = "start", revision = 1, pending = null
  const unavailable = key => withdrawn || absent.has(key)
  const pair = key => key==="chief" || key==="architect"
  const blockedBy = () => {
    if(!allowed())return "当前项目未授权"
    if(paused("architect"))return "技术架构师的"+(state.memberPaused?"成员身份":"项目绑定")+"已暂停"
    if(withdrawn)return "共享版本已撤回"
    if(absent.has("chief"))return "AI Chief 未绑定这份技能"
    if(absent.has("architect"))return "技术架构师未绑定这份技能"
    return ""
  }
  function skills(){
    return `<div class="lines">
      <div><div class="grow"><b>${specialties[id]}</b><small>专属技能 · v1 · ${bot[0]}</small></div><span class="ok">已绑定</span></div>
      ${pair(id)?`<div><div class="grow"><b>${method}</b><small>共享技能 · 本项目分别绑定</small></div>
        ${unavailable(id)?`<span class="wait">${withdrawn?"已撤回":"未绑定"}</span>`:'<span class="ok">已绑定</span>'}</div>`:""}
    </div>
    ${pair(id)?`<section class="sheet stack tight co-method">
      <div class="row">${["chief","architect"].map(key=>`<a class="row" href="${url("tools",key)}">${token(bots[key])}${bots[key][0]}${unavailable(key)?" · 不可用":""}</a>`).join("")}</div>
      <p>共享做事方法。资料、工作记忆和权限各自独立。</p>
      ${unavailable(id)?"":`<details><summary>查看方法 · 按需选用</summary>
        <ol><li>探索、定义、体验。用一次真实经历写愿景，先试最短路径。</li>
        <li>架构、版本、工程。找出反例，划定首版和回退办法。</li>
        <li>实施、验收、复盘。区分实测与推断，把教训变成下次可验证的动作。</li></ol>
        <a href="../../v0.2.2/skills/product-co-creation/SKILL.md" target="_blank" rel="noopener noreferrer">阅读技能原文（新标签页）</a>
      </details>`}
      <div class="rule stack tight">
        <label><input id="co-absent" type="checkbox" ${absent.has(id)?"checked":""}> 模拟解除当前成员的技能绑定</label>
        <label><input id="co-withdraw" type="checkbox" ${withdrawn?"checked":""}> 模拟撤回共享版本</label>
        <a href="#chat/chief">回到 AI Chief 查看交接条件 ${svg("arrow")}</a>
      </div>
    </section>`:"<small>当前没有绑定共享技能。</small>"}`
  }
  function chat(){
    const result = taskCenter.review()
    const reason = blockedBy()
    const problem = paused("architect")?"#role":absent.has("architect")?"#tools":"#tools/chief"
    const methodLink=`<a class="co-method-link" href="#tools/chief">${method}</a>`
    const exchange=result?
      work(bots.chief,"已按你确认的愿景发起只读评审。",methodLink)+
      request(`<a href="#chat">@技术架构师</a> 请复核「${result.packet.label}」，给出风险和验收样例。`,bots.chief)+
      work(bots.architect,result.body,`<a class="co-follow" href="#tasks/C-01">查看风险、验收样例和交接原文 ${svg("arrow")}</a><small>只读评审 · ${result.status}</small>`):
      work(bots.chief,"我先把你的想法写下来。可以试试省去建画布这一步，看看能不能更快核对数字。",methodLink+`
      <article class="co-brief stack">
        <div class="split"><label for="co-vision"><b>愿景草案</b></label><small id="co-count"></small></div>
        <textarea id="co-vision" rows="3" maxlength="480" aria-describedby="co-count"></textarea>
        <div class="co-questions"><span>待确认</span><p id="co-question" aria-live="polite">${reviews[focus].question}</p><span>先放一放</span><p>自动归档、批量导入。尚未排期。</p></div>
        <div class="co-recipient stack tight">
          <div class="row">${token(bots.architect)}<b>技术架构师</b><small>建议只读评审</small></div>
          <fieldset><legend>这次先看什么？</legend>${Object.entries(reviews).map(([key,review])=>
            `<label><input name="co-focus" type="radio" value="${key}" ${key===focus?"checked":""}> ${review.label}</label>`).join("")}</fieldset>
        </div>
        ${reason?`<p class="wait" role="status">${reason}。<a href="${problem}">查看原因</a></p>`:""}
        <div class="split"><small>草案只留在本页，刷新清除</small>${btn("coPreview","预览交接 "+svg("arrow"),"primary",!!reason)}</div>
      </article>`)
    return `<section class="member-chat co-chat">
      <div class="thread-feed" aria-label="共创对话" tabindex="0">
        ${request("我只想选个文件看摘要，还得先弄懂项目和画布。摘要里的数字又不知道去哪核对。")}
        ${exchange}
        <details><summary>其他示例 · 这周应该先做什么？</summary>
          ${request("这周应该先做什么？")}
          ${work(bots.chief,"建议先核对架构报告中的恢复流程，再安排文档对齐。需要你确认后才会分派。")}
        </details>
      </div>
      ${composer()}
    </section>`
  }
  function mount(){
    pending=null
    const input=$("#co-vision")
    if(input){
      input.value=draft
      const update=()=>{
        $("#co-count").textContent=input.value.trim()?`${input.value.length} / 480`:"请写下要交接的愿景"
        $('[data-action="coPreview"]').disabled=!!blockedBy() || !input.value.trim()
      }
      input.oninput=()=>{draft=input.value;revision++;pending=null;update()}
      for(const radio of document.querySelectorAll('[name="co-focus"]')){
        radio.onchange=()=>{
          focus=radio.value
          pending=null
          $("#co-question").textContent=reviews[focus].question
        }
      }
      update()
    }
    for(const control of document.querySelectorAll("#co-absent,#co-withdraw")){
      control.onchange=()=>{
        if(control.id==="co-withdraw")withdrawn=control.checked
        else if(control.checked)absent.add(id)
        else absent.delete(id)
        render()
        document.getElementById(control.id).focus()
      }
    }
  }
  function preview(){
    if(page!=="chat" || id!=="chief" || blockedBy() || !draft.trim() || taskCenter.review())return
    pending=Object.freeze({vision:draft,revision,version:state.version,focus,label:reviews[focus].label,excluded:reviews[focus].excluded})
    show("交给技术架构师看什么？",fields([
      ["接收方",`Centaurus · 技术架构师 v${pending.version}`],
      ["愿景 r"+revision,'<p id="co-copy"></p>'],["待确认",reviews[pending.focus].question],
      ["已排除方案",pending.excluded],
      ["交付",pending.label+" · 一条建议、一个风险和可复验的例子。"],
      ["方法",method+" · 仅用本次文字，不带文件、历史对话、记忆或审批。"],
      ["本次限制","只读评审，不写代码、不排期、不外发。仅模拟一次，无模型调用，0 元。"]
    ]),btn("coConfirm","确认交接","primary"))
    $("#co-copy").textContent=pending.vision
    dialog.addEventListener("close",()=>{
      if(!dialog.open && dialog.querySelector('[data-action="coConfirm"]')){
        pending=null
        dialog.replaceChildren()
      }
    },{once:true})
  }
  function confirm(el){
    const packet=pending
    pending=null
    if(!packet || !dialog.contains(el) || taskCenter.review() || blockedBy() ||
       page!=="chat" || id!=="chief" || packet.revision!==revision || packet.version!==state.version){
      notify("交接预览已失效，请重新核对。")
      return
    }
    const review=reviews[packet.focus]
    taskCenter.addReview({
      packet, slot:0, session:true, title:"首份摘要如何核对出处", project:scope, group:"review", status:"待验收",
      meta:`AI Chief → 技术架构师 v${packet.version} · C-01`, time:"本次模拟", action:"查看成果",
      hint:packet.label+" · 评审建议已整理，请核对。", heading:packet.label+" · 评审建议", body:review.suggestion,
      second:review.test, risk:review.risk, question:review.question,
      steps:[`AI Chief v1 整理愿景 r${packet.revision}，用户确认本次范围。`,
        `技术架构师 v${packet.version} 接手。两位成员分别绑定${method}。`,
        "仅模拟方案评审。未读取文件、改动代码或执行测试。"]
    })
    dialog.replaceChildren()
    location.hash="tasks/C-01"
  }
  function resetDraft(){
    draft=initial
    revision=1
    focus="start"
    pending=null
  }
  return {instruction,skills,chat,mount,preview,confirm,resetDraft}
})()
