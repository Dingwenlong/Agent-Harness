import React,{useLayoutEffect,useRef,useState} from "react"
import {ArrowRight} from "lucide-react"
import {text as tr,uiLocale} from "../../shared/uiLocale"
import mark from "../assets/centaurus.svg"
import "./launch.css"

// Only the host decides readiness. Skipping the artwork or reaching the end
// of the CSS timeline cannot make a project available, or retry a request.
export function Launch({animate,retry,error}:{animate:boolean;retry?:()=>void;error?:string}){
  const dialog=useRef<HTMLDialogElement>(null)
  const [skipped,skip]=useState(false)
  const [reduced,reduce]=useState(()=>matchMedia("(prefers-reduced-motion: reduce)").matches)
  const failed=error!==undefined
  const scene=animate&&!skipped&&!failed
  const locale=uiLocale()

  useLayoutEffect(()=>{
    const node=dialog.current!
    const motion=matchMedia("(prefers-reduced-motion: reduce)")
    function stop(){if(motion.matches)reduce(true)}
    motion.addEventListener("change",stop)
    node.showModal()
    return ()=>{motion.removeEventListener("change",stop);node.close()}
  },[])
  useLayoutEffect(()=>{
    const node=dialog.current!
    if(failed)skip(true)
    const active=node.querySelector("button")??node.querySelector<HTMLElement>("[tabindex]")!
    active.focus({preventScroll:true})
  },[scene,failed,!!retry])
  useLayoutEffect(()=>{
    if(!scene)return
    const root=dialog.current!
    const tank=root.querySelector(".launch-tank")!
    const landing=root.querySelector(".launch-landing")!
    const feed=root.querySelector("#launch-feed")!
    const course=root.querySelector("#launch-course")!
    function plot(){
      const start=tank.getBoundingClientRect(),end=landing.getBoundingClientRect()
      // The star in the original 80 × 80 mark is centered at (52.7, 39.7).
      const x=start.left+start.width*52.7/80,y=start.top+start.height*39.7/80
      const dx=end.left+end.width/2-x,dy=end.top+end.height/2-y
      const inlet=start.left+start.width*.1
      feed.setAttribute("d",`M-5 ${y+inlet*.38} Q${inlet*.25} ${y} ${inlet} ${y}`)
      course.setAttribute("d",`M${x} ${y} c${dx*.36} 0 ${dx*.73} ${dy*.17} ${dx} ${dy}`)
    }
    plot()
    const observer=new ResizeObserver(plot)
    observer.observe(root)
    observer.observe(root.querySelector(".launch-copy")!)
    return ()=>observer.disconnect()
  },[scene,locale])

  return <dialog ref={dialog} id="launch" aria-label={tr("launch.title")} aria-describedby="launch-message"
    aria-busy={!failed} data-motion={scene&&!reduced} data-scene={scene}
    onCancel={e=>{e.preventDefault();skip(true)}}
    onKeyDown={e=>{
      e.stopPropagation()
      if(e.key==="Tab")e.preventDefault()
      if(e.key==="Escape"){e.preventDefault();skip(true)}
    }}>
    {scene?<React.Fragment>
    <div className="launch-sky" aria-hidden="true">
      <div className="launch-horizon"></div>
      <svg viewBox="0 0 1000 600" preserveAspectRatio="xMidYMid slice">
        <defs>
          <path id="launch-beacon" d="M0 -11Q1 -1 11 0Q1 1 0 11Q-1 1 -11 0Q-1 -1 0 -11Z"/>
        </defs>
        <g className="launch-stars">
          <path d="M57 144h.1M98 315h.1M151 54h.1M174 223h.1M209 383h.1M268 113h.1M317 205h.1M375 55h.1M443 129h.1M542 74h.1M572 399h.1M611 163h.1M667 311h.1M717 92h.1M787 349h.1M874 279h.1M931 166h.1M946 410h.1"/>
          <use href="#launch-beacon" transform="translate(159 152) scale(.53)"/>
          <use href="#launch-beacon" transform="translate(310 342) scale(.46)"/>
          <use href="#launch-beacon" transform="translate(622 110) scale(.42)"/>
          <use href="#launch-beacon" transform="translate(851 353) scale(.55)"/>
        </g>
        <g className="launch-target-star">
          <g className="launch-chart">
            <path d="M685 64L762 147L832 124L922 220M762 147L794 224"/>
            <circle cx="685" cy="64" r="2"/><circle cx="762" cy="147" r="3"/>
            <circle cx="922" cy="220" r="2"/><circle cx="794" cy="224" r="2"/>
            <circle className="launch-landing" cx="832" cy="124" r="19" fill="none"/>
          </g>
          <g transform="translate(832 124)">
            <circle className="launch-arrival" r="12"/>
            <use className="launch-destination" href="#launch-beacon"/>
          </g>
        </g>
      </svg>
    </div>
    <div className="launch-copy">
      <div className="launch-tank" aria-hidden="true">
        <img src={mark} alt=""/>
        <svg viewBox="0 0 80 80">
          <defs>
            <image id="launch-mark" href={mark} width="80" height="80"/>
            <mask id="launch-fuel-mask" style={{maskType:"alpha"}}><use href="#launch-mark"/></mask>
            <clipPath id="launch-fuel-level">
              <path className="launch-wave" d="M0 0q10 -5 20 0t20 0 20 0 20 0 20 0 20 0 20 0 20 0v90H0Z"/>
            </clipPath>
          </defs>
          <g clipPath="url(#launch-fuel-level)">
            <use href="#launch-mark"/>
            <g mask="url(#launch-fuel-mask)">
              <path className="launch-wave" d="M0 0q10 -5 20 0t20 0 20 0 20 0 20 0 20 0 20 0 20 0"/>
              <g className="launch-bubbles">
                <circle cx="33" cy="74" r="1.8"/><circle cx="22" cy="70" r="1.2"/>
                <circle cx="13" cy="68" r="2"/><circle cx="19" cy="60" r="1"/>
                <circle cx="10" cy="56" r="1.1"/><circle cx="21" cy="48" r="1.7"/>
                <circle cx="32" cy="44" r="1.3"/><circle cx="42" cy="40" r="2.1"/>
              </g>
            </g>
          </g>
          <circle className="launch-ignition" cx="52.7" cy="39.7" r="15"/>
        </svg>
      </div>
      <p id="launch-message"><span>{tr("launch.fuel")}</span><span>{tr("launch.depart")}</span></p>
    </div>
    <svg className="launch-flight" aria-hidden="true">
      <defs>
        <path id="launch-feed" pathLength="1"/>
        <path id="launch-course" pathLength="1"/>
      </defs>
      <use className="launch-track" href="#launch-feed"/>
      <use className="launch-charge" href="#launch-feed"/>
      <use className="launch-track" href="#launch-course"/>
      <use className="launch-trail" href="#launch-course"/>
      <g className="launch-traveller"><use className="launch-spark" href="#launch-beacon"/></g>
    </svg>
    <button type="button" className="launch-skip" onClick={()=>skip(true)}>{tr("launch.skip")}<ArrowRight size={15} aria-hidden="true"/></button>
    </React.Fragment>:<div className="launch-wait" tabIndex={-1}>
      <img src={mark} alt="" width={38} height={38}/>
      <p id="launch-message" role={failed?"alert":"status"}>{failed?error:tr("chat.wait")}</p>
      {failed&&retry&&<button type="button" className="outline" onClick={retry}>{tr("common.retry")}</button>}
    </div>}
  </dialog>
}
