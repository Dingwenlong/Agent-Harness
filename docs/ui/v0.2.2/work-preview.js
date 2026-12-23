// Local examples for BOT-38. All templates, actions and style properties belong
// to the host. Free text only travels from the note to the editable composer.
const workPreview = (() => {
  const glyph = {
    tune:"M3 7h4m4 0h10M3 17h10m4 0h4M7 7a2 2 0 1 0 4 0 2 2 0 1 0-4 0M13 17a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
    reset:"M4 10a8 8 0 1 1 1 6M4 4v6h6", minus:"M5 12h14",
    arrow:"M12 20V4M5 11l7-7 7 7", paper:"M6 3h8l4 4v14H6zM14 3v5h4M9 12h6m-6 4h4",
    compare:"M12 3v18M9 5H4v14h5m6-14h5v14h-5",
  }
  const icon = key => `<svg aria-hidden="true" viewBox="0 0 24 24"><path d="${glyph[key]}"/></svg>`
  const control = (key, name, image) =>
    `<button type="button" data-control="${key}" title="${name}" aria-label="${name}">${icon(image)}</button>`
  const examples = {
    rail:{
      title:"右侧 Bot 状态", page:"知识笔记",
      question:"小 Bot 运行时，怎么展示状态比较合适？",
      answer:"头像保持单色，只在右下角显示状态。需要你确认的事优先提醒，空闲时隐藏角标。",
      scenarios:["日常协作","需要处理","全部空闲"],
      fields:[["右栏宽度","--demo-rail",32,60,44],["角标大小","--demo-dot",4,10,6]],
      summary:"天线、耳机和猫耳头像从上往下排列。运行中显示蓝点，待确认显示橙色菱形。受阻显示感叹号，暂停显示双竖线，空闲无角标。",
      render:renderRail,
    },
    report:{
      title:"架构报告布局",page:"检查报告",
      question:"检查报告里，能先看到阻断项，再按需展开证据吗？",
      answer:"按风险从高到低排列。点击条目就能查看依据，待核实的内容单独列出。",
      scenarios:["有阻断项","仅有建议","待核实"],
      fields:[["条目间距","--demo-gap",4,16,9],["标题字号","--demo-size",12,18,14]],
      summary:"报告依次列出阻断项、修复建议与待核实项。展开条目可查看示例证据。证据缺失时保留提示，不推定检查通过。",
      render:renderReport,
    },
  }
  const members=["技术架构师","项目助理","知识管理员"]
  const status={
    running:["运行中","正在核对发布清单","已完成 2 / 4 步"],
    review:["等你确认","发布会邀请函已拟好","请核对收件人和正文"],
    blocked:["受阻","缺少发布分支快照","等待补充可读资料"],
    paused:["已暂停","术语整理已暂停","已保留当前进度"],
    idle:["空闲","暂无进行中的任务",""],
  }
  const situations=[["running","review","idle"],["blocked","review","paused"],["idle","idle","idle"]]
  const signal = s=>`<i aria-hidden="true" class="bot-signal" data-state="${s}"></i>`
  function renderRail(mock,index){
    const states=situations[index]
    mock.innerHTML=`<div class="dv-notes">
      <div class="dv-file">${icon("paper")}发布会筹备清单</div>
      <div class="dv-list"><b>本周安排</b>
        ${["确认参会名单","校对演示文稿","整理现场资料"].map((text,i)=>
          `<label><input type="checkbox" ${!i?"checked":""}>${text}</label>`).join("")}
      </div>
      <div class="dv-hint" role="status"></div>
    </div>
    <div class="dv-faces" role="group" aria-label="示例 Bot">
      ${states.map((s,i)=>`<button type="button" aria-pressed="false" aria-label="${members[i]} · ${status[s][0]}">${signal(s)}</button>`).join("")}
    </div>`
    const faces=[...mock.querySelectorAll(".dv-faces button")]
    const hint=mock.querySelector(".dv-hint")
    const sampleIcons=document.querySelectorAll(".bot-rail .bot-face svg")
    let pinned=-1
    function show(i){
      hint.hidden=i<0
      faces.forEach((el,j)=>{
        el.classList.toggle("highlight",i===j)
        el.setAttribute("aria-pressed",String(pinned===j))
      })
      if(i<0)return
      const s=states[i], [label,subject,detail]=status[s]
      hint.innerHTML=`<div><b>${members[i]}</b><span>${signal(s)}${label}</span></div>
        ${subject}${detail?`<small>${detail}</small>`:""}`
    }
    faces.forEach((button,i)=>{
      button.prepend(sampleIcons[i].cloneNode(true))
      button.onpointerenter=e=>{if(e.pointerType!=="touch"&&pinned<0)show(i)}
      button.onfocus=()=>{if(pinned<0)show(i)}
      button.onblur=button.onpointerleave=()=>{if(pinned<0)show(-1)}
      button.onclick=()=>{pinned=pinned===i?-1:i;show(pinned)}
    })
    mock.onkeydown=e=>{if(e.key==="Escape"){pinned=-1;show(-1)}}
    mock.onclick=e=>{if(!e.target.closest(".dv-faces button")){pinned=-1;show(-1)}}
    show([1,0,-1][index])
    const legend=[...new Set(states)].map(s=>`<span>${signal(s)}${status[s][0]}${s==="idle"?" · 无角标":""}</span>`)
    return legend.join("")
  }

  const findings=[
    ["P0","重复提交会生成两条记录","样例 T4 · 断线后重试，同一份申请出现两条回执。"],
    ["P1","需要补充恢复用例","样例 T2 · 未覆盖进度恢复后的第二次提交。"],
    ["P2","统一任务状态的用词","样例 D2 · 文档写作「核对中」，页面写作「待核对」。"],
    ["待核实","缺少本次构建的测试记录","样例 T5 · 缺少原始回执，无法判断是否已通过。"],
  ]
  const reportRows=[[0,1,3],[1,2],[3]]
  function renderReport(mock,index,t){
    const rows=reportRows[index]
    mock.innerHTML=`<div class="dv-report">
      <div class="dv-file">${icon("paper")}架构一致性检查 <small>${t("itemCount","{n} 项").replace("{n}",rows.length)}</small></div>
      ${rows.map((k,i)=>{
        const [grade,title,proof]=findings[k]
        return `<details ${i?"":"open"}><summary><span data-grade="${grade}">${grade}</span>${title}</summary><p>${proof}</p></details>`
      }).join("")}
    </div>`
    return t("proofHint","点击条目查看示例证据")
  }

  // A client may pin a single registered example. Only host-owned labels are translated.
  function mount(root,composer,initial,{fixed=false, local=new Map(), t=(_,original)=>original}={}){
    const report=examples.report
    const translatedReport={
      ...report,title:t("reportTitle",report.title),page:t("reportPage",report.page),
      scenarios:report.scenarios.map((label,i)=>t("reportScene"+i,label)),
      fields:report.fields.map(([label,...spec],i)=>[t("reportField"+i,label),...spec]),
    }
    root.innerHTML=`<div class="dv-bar">
      <div class="dv-scenes" role="group" aria-label="${t("switchScene","切换预览场景")}"></div>
      ${fixed?"":`<select aria-label="预览示例">
        <option value="rail">右侧 Bot 状态</option><option value="report">架构报告布局</option>
        <option value="fallback">只读回退示例</option>
      </select>`}
    </div>
    <div class="dv-stage">
      <div class="dv-canvas">
        <div class="dv-window">
          <div class="dv-title"><img src="../centaurus.svg" alt="">${t("sampleProject","示例项目")} <span>/</span> <b></b>
            <div aria-hidden="true"><i></i><i></i><i></i></div></div>
          <div class="dv-body"></div>
          <div class="dv-legend"></div>
        </div>
        ${control("open",t("showControls","打开设计控件"),"tune")}
      </div>
      <section class="dv-controls" aria-label="${t("designControls","设计控件")}">
        <div class="dv-heading">${t("designControls","设计控件")}
          ${control("compare",t("compareDesign","对比原稿"),"compare")}${control("reset",t("resetDesign","重置全部参数"),"reset")}${control("fold",t("hideControls","收起设计控件"),"minus")}
        </div>
        <b class="dv-name"></b>
        <div class="dv-fields"></div>
        <div class="dv-note">
          <input type="text" aria-label="${t("comment","补充修改意见")}" maxlength="120" placeholder="${t("describe","描述这些更改…")}">
          ${control("insert",t("insertDraft","带入对话草稿"),"arrow")}
        </div>
      </section>
    </div>
    <div class="dv-foot"><span role="status"></span><button type="button" data-control="plain"></button></div>`
    const get=s=>root.querySelector(s)
    const button=key=>get(`[data-control="${key}"]`)
    const picker=get("select"),scenes=get(".dv-scenes"),stage=get(".dv-stage")
    const controls=get(".dv-controls"),note=get(".dv-note input"),tip=get(".dv-foot span")
    const frame=get(".dv-window"),fields=get(".dv-fields")
    const separator=t("listSeparator","，"),stop=t("sentenceStop","。")
    let sample,draft,comparing=false,plain=false
    const original=()=>sample.fields.map(f=>f[4])
    const changes=()=>sample.fields.flatMap(([label,,,,base],i)=>
      draft.values[i]===base?[]:[`${label} ${base} → ${draft.values[i]} px`])
    const guide=()=>sample===examples.rail?"悬停查看状态，点击头像固定提示。":t("layoutHint","展开证据，试试不同的字号和间距。")
    function paint(){
      draft.comparing=comparing
      const diff=changes()
      const values=comparing?original():draft.values
      sample.fields.forEach(([,prop,min,max,base],i)=>{
        frame.style.setProperty(prop,values[i]+"px")
        const range=fields.querySelectorAll("input")[i]
        range.value=values[i]
        range.style.setProperty("--filled",100*(values[i]-min)/(max-min)+"%")
        range.disabled=comparing
        range.setAttribute("aria-valuetext",values[i]+" "+t("pixels","像素"))
        range.nextElementSibling.textContent=values[i]
        range.previousElementSibling.disabled=comparing||draft.values[i]===base
      })
      button("compare").disabled=!diff.length
      button("compare").setAttribute("aria-pressed",String(comparing))
      button("reset").disabled=comparing||!diff.length
      button("insert").disabled=comparing||(!diff.length&&!note.value.trim())
      get(".dv-name").textContent=sample.title+(comparing?" · "+t("originalDesign","原稿"):"")
      tip.textContent=comparing?t("compareHint","正在查看原稿，再点对比可返回调整。"):diff.join(separator)||guide()
    }
    function scene(index){
      if(draft.scene!==index)delete draft.expanded
      draft.scene=index
      Array.from(scenes.children).forEach((b,i)=>b.setAttribute("aria-pressed",String(index===i)))
      get(".dv-title b").textContent=sample.page
      const body=get(".dv-body")
      body.onclick=body.onkeydown=null
      get(".dv-legend").innerHTML=sample.render(body,index,t)
      if(fixed){
        const details=[...body.querySelectorAll("details")]
        details.forEach((item,i)=>{
          if(draft.expanded)item.open=draft.expanded[i]
          item.ontoggle=()=>{if(item.isConnected)draft.expanded=details.map(el=>el.open)}
        })
      }
    }
    function fold(value){
      draft.folded=value
      controls.hidden=value
      stage.classList.toggle("folded",value)
      button("open").hidden=!value
    }
    function mode(textOnly,compare=false){
      plain=textOnly
      comparing=compare
      if(sample){draft.plain=plain;draft.comparing=comparing}
      button("plain").hidden=!sample
      button("plain").textContent=plain?t("interactiveView","返回交互预览"):t("plainView","仅看文字")
      scenes.hidden=stage.hidden=plain
      if(plain){
        tip.textContent=sample?sample.scenarios[draft.scene]+" · "+sample.summary+" "+
          sample.fields.map(([label],i)=>label+" "+draft.values[i]+" px").join(separator)+stop:
          "这份草案含有未登记的组件，已切换到只读摘要。没有执行任何操作。"
      }else paint()
    }
    function choose(){
      const key=fixed?initial:picker.value
      sample=key==="report"?translatedReport:Object.hasOwn(examples,key)?examples[key]:null
      document.getElementById("preview-question").textContent=sample?.question??"如果收到不支持的工作页，会怎么显示？"
      document.getElementById("preview-answer").textContent=sample?.answer??"保留可核对的文字，关闭交互。"
      scenes.replaceChildren()
      fields.replaceChildren()
      get(".dv-body").replaceChildren()
      note.value=""
      if(!sample){mode(true);return}
      if(!local.has(key))local.set(key,{values:original(),scene:0,note:""})
      draft=local.get(key)
      note.value=draft.note
      fold(fixed&&!!draft.folded)
      sample.scenarios.forEach((label,i)=>{
        const b=document.createElement("button")
        b.type="button";b.textContent=label
        b.onclick=()=>scene(i)
        scenes.append(b)
      })
      fields.innerHTML=sample.fields.map(([label,,min,max],i)=>`<div>
        <label for="dv-field-${i}">${label} (px)</label>
        ${control("reset-"+i,t("resetField","重置{label}").replace("{label}",label),"reset")}
        <input id="dv-field-${i}" type="range" min="${min}" max="${max}" step="1">
        <output for="dv-field-${i}"></output>
      </div>`).join("")
      fields.querySelectorAll("input").forEach((range,i)=>{
        range.oninput=()=>{draft.values[i]=range.valueAsNumber;paint()}
        button("reset-"+i).onclick=()=>{draft.values[i]=original()[i];paint();range.focus()}
      })
      scene(draft.scene)
      mode(fixed&&!!draft.plain,fixed&&!!draft.comparing)
    }
    function insert(){
      if(!root.isConnected||!composer.isConnected||stage.hidden||controls.hidden||button("insert").disabled)return
      const diff=changes()
      const feedback=note.value.trim()
      const line="「"+sample.title+" · "+sample.scenarios[draft.scene]+"」"+
        [diff.join(separator),feedback].filter(Boolean).join(stop)
      const next=composer.value+(composer.value&&!composer.value.endsWith("\n")?"\n":"")+line
      // A language change may relabel the same edits. Only compare intact lines still in this draft.
      const lines=composer.value.split("\n")
      const edits=[draft.scene,...draft.values].join("/")
      draft.added=(draft.added||[]).filter(item=>lines.includes(item.line))
      if(draft.added.some(item=>item.edits===edits&&(!feedback||feedback===item.feedback))||
         lines.some(prev=>prev===line||(!feedback&&prev.startsWith(line+stop)))){
        tip.textContent=t("alreadyInserted","这组修改已在对话草稿中。")
      }else if(next.length>composer.maxLength){
        tip.textContent=t("overLimit","超出草稿上限 {n} 个字符，请精简后重试。原文已保留。").replace("{n}",next.length-composer.maxLength)
        return
      }else{
        composer.value=next
        draft.added.push({edits,feedback,line})
        composer.dispatchEvent(new Event("input",{bubbles:true}))
        note.value=draft.note=""
        paint()
        tip.textContent=t("insertedDraft","已带入对话草稿，可继续编辑。尚未发送。")
      }
      composer.focus()
      composer.setSelectionRange(composer.value.length,composer.value.length)
    }
    if(picker){picker.value=initial;picker.onchange=choose}
    button("fold").onclick=()=>{comparing=false;paint();fold(true);button("open").focus()}
    button("open").onclick=()=>{fold(false);button("fold").focus()}
    button("reset").onclick=()=>{draft.values=original();paint();fields.querySelector("input").focus()}
    button("compare").onclick=()=>{comparing=!comparing;paint()}
    button("plain").onclick=()=>mode(!plain)
    button("insert").onclick=insert
    note.oninput=()=>{draft.note=note.value;paint()}
    note.onkeydown=e=>{
      if(e.key==="Enter"&&!e.isComposing){e.preventDefault();insert()}
    }
    controls.onkeydown=e=>{
      if(e.key!=="Escape"||e.isComposing)return
      if(comparing){comparing=false;paint();button("compare").focus()}
      else button("fold").click()
    }
    choose()
  }
  return {
    mount,
    reportSummary:reportRows[0].map(i=>findings[i][0]+" · "+findings[i][1]).join("\n"),
    reportEvidence:findings[0][2],
  }
})()
