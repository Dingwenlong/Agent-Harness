// 启航只模拟首次加载。重播不重绘页面，也不触碰任务或 Bot 的演示数据。
{
  const launch = document.createElement("dialog")
  launch.id = "launch"
  launch.setAttribute("aria-label","Centaurus 启航")
  launch.setAttribute("aria-describedby","launch-message")
  launch.innerHTML = `
    <div class="sky" aria-hidden="true">
      <div class="horizon"></div>
      <svg viewBox="0 0 1000 600" preserveAspectRatio="xMidYMid slice">
        <defs>
          <path id="beacon" d="M0 -11Q1 -1 11 0Q1 1 0 11Q-1 1 -11 0Q-1 -1 0 -11Z"/>
        </defs>
        <g class="stars">
          <path d="M57 144h.1M98 315h.1M151 54h.1M174 223h.1M209 383h.1M268 113h.1M317 205h.1M375 55h.1M443 129h.1M542 74h.1M572 399h.1M611 163h.1M667 311h.1M717 92h.1M787 349h.1M874 279h.1M931 166h.1M946 410h.1"/>
          <use href="#beacon" transform="translate(159 152) scale(.53)"/>
          <use href="#beacon" transform="translate(310 342) scale(.46)"/>
          <use href="#beacon" transform="translate(622 110) scale(.42)"/>
          <use href="#beacon" transform="translate(851 353) scale(.55)"/>
        </g>
        <g class="target-star">
          <g class="chart">
            <path d="M685 64L762 147L832 124L922 220M762 147L794 224"/>
            <circle cx="685" cy="64" r="2"/><circle cx="762" cy="147" r="3"/>
            <circle cx="922" cy="220" r="2"/><circle cx="794" cy="224" r="2"/>
            <circle class="landing" cx="832" cy="124" r="19" fill="none"/>
          </g>
          <g transform="translate(832 124)">
            <circle class="arrival" r="12"/>
            <use class="destination" href="#beacon"/>
          </g>
        </g>
      </svg>
    </div>
    <div class="launch-copy">
      <div class="tank" aria-hidden="true">
        <img src="../centaurus.svg" alt="">
        <svg viewBox="0 0 80 80">
          <defs>
            <image id="launch-mark" href="../centaurus.svg" width="80" height="80"/>
            <mask id="fuel-mask" mask-type="alpha"><use href="#launch-mark"/></mask>
            <clipPath id="fuel-level">
              <path class="wave" d="M0 0q10 -5 20 0t20 0 20 0 20 0 20 0 20 0 20 0 20 0v90H0Z"/>
            </clipPath>
          </defs>
          <g clip-path="url(#fuel-level)">
            <use href="#launch-mark"/>
            <g mask="url(#fuel-mask)">
              <path class="wave" d="M0 0q10 -5 20 0t20 0 20 0 20 0 20 0 20 0 20 0 20 0"/>
              <g class="bubbles">
                <circle cx="33" cy="74" r="1.8"/><circle cx="22" cy="70" r="1.2"/>
                <circle cx="13" cy="68" r="2"/><circle cx="19" cy="60" r="1"/>
                <circle cx="10" cy="56" r="1.1"/><circle cx="21" cy="48" r="1.7"/>
                <circle cx="32" cy="44" r="1.3"/><circle cx="42" cy="40" r="2.1"/>
              </g>
            </g>
          </g>
          <circle class="ignition" cx="52.7" cy="39.7" r="15"/>
        </svg>
      </div>
      <p id="launch-message"><span>正在加注燃料</span>，<span>准备前往半人马座…</span></p>
    </div>
    <svg class="flight" aria-hidden="true">
      <defs>
        <path id="feed" pathLength="1"/>
        <path id="course" pathLength="1"/>
      </defs>
      <use class="track" href="#feed"/>
      <use class="charge" href="#feed"/>
      <use class="track" href="#course"/>
      <use class="trail" href="#course"/>
      <g class="traveller"><use class="spark" href="#beacon"/></g>
    </svg>
    <button autofocus>跳过 ${svg("arrow")}</button>`
  document.body.append(launch)
  // 航线与窗口共用 CSS 像素坐标。标志中的四角星在原图 80 × 80 的 (52.7, 39.7)。
  function plot(){
    if(!launch.open)return
    const mark = launch.querySelector(".tank").getBoundingClientRect()
    const end = launch.querySelector(".landing").getBoundingClientRect()
    const x = mark.left + mark.width * 52.7/80, y = mark.top + mark.height * 39.7/80
    const dx = end.left + end.width/2 - x, dy = end.top + end.height/2 - y
    const inlet = mark.left + mark.width * .1
    launch.querySelector("#feed").setAttribute("d",
      `M-5 ${y+inlet*.38} Q${inlet*.25} ${y} ${inlet} ${y}`)
    launch.querySelector("#course").setAttribute("d",
      `M${x} ${y} c${dx*.36} 0 ${dx*.73} ${dy*.17} ${dx} ${dy}`)
  }
  window.addEventListener("resize",plot)
  let timeout
  function play(){
    clearTimeout(timeout)
    launch.showModal()
    plot()
    timeout = setTimeout(()=>launch.close(),3000)
  }
  launch.querySelector("button").onclick = ()=>launch.close()
  launch.onclose = ()=>{if(!launch.open)clearTimeout(timeout)}
  window.addEventListener("hashchange",()=>launch.close())
  document.querySelector("#replay").onclick = play
  if(document.body.hasAttribute("data-launch") && !location.hash) play()
}
