const $ = selector => document.querySelector(selector);
const form = $('#connect');
const csrf = form.elements.csrf.value;
const guide = $('#guide');
const actions = $('#actions');
let polling, mock = false, stopped = false, busy = false, initialPost = 0;
let real = {phase:'idle'};
const labels = {
  idle: ['连接 ChatGPT 套餐', '登录 ChatGPT，查看个人 Harness 获得的权限。', '待验证', '待授权'],
  waiting: ['请在 OpenAI 页面继续', '在新标签页登录并确认权限。完成后，本页会自动更新。', '等待登录', '待授权'],
  checking: ['正在核验授权', '本机正在验证身份签名、检查套餐权限并清理临时会话。', '核验中', '核验中'],
  granted: ['已验证套餐授权', 'OpenAI 已在本次回执中授予套餐使用权限。', '已验证', '已授权'],
  identity_only: ['仅验证了账号身份', '本次登录没有授予套餐使用权限。可重新申请。', '已验证', '未授权'],
  denied: ['已拒绝授权', '没有获得新的套餐权限。你可以随时重新开始。', '未验证', '未授权'],
  cancelled: ['已取消本次验证', '不会接受此流程后续返回的授权结果。请关闭之前的登录标签页。', '已取消', '未核验'],
  expired: ['本次验证已超时', '回调窗口已关闭。请从这里重新发起，勿刷新旧授权页。', '已超时', '未核验'],
  error: ['未能完成核验', '请返回演示页重试，或先查看模拟流程。', '未确认', '未核验'],
  stopped: ['本机演示已停止', '重新运行本地演示后即可再试。', '已停止', '未核验'],
  choice: ['模拟授权选择', '假设你已在 OpenAI 完成登录。选择一种授权结果，看看 Harness 如何判断。', '模拟已登录', '等待选择'],
};
const reasons = {
  provider: '官方授权未完成。请检查账号、工作区和应用的可用资格。',
  startup: '无法准备本机回调或注册信息。请检查本机目录和回环端口。',
  account: '返回的账号与原注册不匹配，已拒绝替换。请使用原先的账号。',
  exchange: 'OpenAI 未接受这次换码。请重新开始授权，不要重复使用之前的链接。',
  identity: '身份签名或身份声明未通过验证。本次结果不会被采用。',
  network: '连接 OpenAI 失败，或响应无法校验。请检查网络后重新尝试。',
  discovery: '无法确认官方身份服务的配置。已停止该次请求。',
  invalid: '官方回调缺少必要字段或包含冲突信息。请重新开始。',
  expired: '本次请求已过期。请关闭之前的标签页后重试。',
  local: '本机服务不可用。请确认演示仍在运行，或刷新页面重新连接。',
};
const clearMessages = {
  confirmed:'已丢弃令牌，OpenAI 已确认撤销本次可续期会话。',
  unconfirmed:'已丢弃令牌。远端撤销未确认，请在 ChatGPT 设置中检查应用连接。',
  not_issued:'未收到刷新令牌。已丢弃本次返回的令牌。',
};

function button(text, fn, style='outline') {
  const b = document.createElement('button');
  b.type = 'button'; b.className = style; b.textContent = text;
  b.onclick = fn;
  actions.append(b);
}
function mark(element, text) {
  element.textContent = text;
  element.dataset.tone = /已验证|已授权|已登录/.test(text) ? 'good'
    : /等待|核验中/.test(text) ? 'wait' : /未授权|未确认/.test(text) ? 'warn' : '';
}
function notice(text, warn=false) {
  $('#notice').textContent = text;
  $('#notice').hidden = !text;
  $('#notice').classList.toggle('warning',warn);
}
function draw(data) {
  const phase = data.phase;
  const [title, summary, identity, plan] = labels[phase] || labels.error;
  const active = phase === 'waiting' || phase === 'checking';
  const done = phase === 'granted' || phase === 'identity_only';
  document.body.dataset.flow = phase;
  $('#title').textContent = title;
  $('#summary').textContent = summary;
  $('#tick').toggleAttribute('hidden',phase !== 'granted');
  $('#lock').toggleAttribute('hidden',phase === 'granted');
  $('#scope').hidden = !done;
  $('#scope').open = false;
  $('#scope-result').textContent = (mock ? '模拟回执' : '已验证身份。授权回执') +
    (phase === 'granted' ? '包含以下权限。' : '未包含以下权限。');
  $('#preview').hidden = !mock;
  mark($('#identity'),identity); mark($('#plan'),plan);
  actions.replaceChildren();
  form.hidden = true;
  $('#simulate').hidden = mock || active || stopped;
  $('#stop').hidden = mock || active || stopped;
  notice('');
  let hint = '';
  if (mock) {
    if (phase === 'choice') {
      button('模拟同意使用套餐', () => draw({ phase:'granted' }), 'success');
      button('模拟仅登录账号', () => draw({ phase:'identity_only' }));
      button('模拟拒绝授权', () => draw({ phase:'denied' }), 'text');
    } else {
      $('#title').textContent = '模拟 · ' + title;
      $('#summary').textContent = phase === 'granted' ? '模拟回执中包含套餐使用权限，Harness 将这两项分别标记为通过。'
        : phase === 'identity_only' ? '模拟回执只有身份信息，Harness 仍不能使用套餐。'
        : '用户没有同意授权，Harness 不再继续。';
      notice('没有登录、发送请求或修改你的真实授权。');
      button('再试一种结果', () => draw({ phase:'choice' }), 'success');
    }
    button('返回真实授权演示', () => {mock = false; draw(real); refresh();}, 'text');
  } else if (active) {
    if (phase === 'waiting') {
      const left = Math.max(0,Math.ceil((data.expires - Date.now())/1000));
      hint = '等待回调 · ' + Math.floor(left/60) + ' 分 ' + String(left%60).padStart(2,'0') + ' 秒';
      notice('若官方页面提示无法授权，可取消后体验模拟流程。');
    } else hint = '请稍候，无需复制授权码。';
    button('取消本次验证', () => post('cancel'));
  } else if (phase === 'stopped') {
    hint = '可以关闭这个标签页。';
  } else if (data.reason === 'local') {
    notice(reasons.local,true);
    button('刷新页面', () => location.reload());
  } else {
    if (phase !== 'granted') {
      form.elements.action.value = phase === 'identity_only' ? 'consent' : 'start';
      form.hidden = false;
      form.querySelector('button').disabled = false;
      hint = '将在新标签页打开 OpenAI 官方授权页';
    }
    if (done) {
      notice([clearMessages[data.cleanup], data.saved === false ? '本机未能保存注册编号。' : ''].filter(Boolean).join(' '),
        data.cleanup === 'unconfirmed' || data.saved === false);
      if (phase === 'granted') {
        button('完成并清空结果', () => post('reset'), 'success');
        hint = '本次未查询剩余额度，也没有测试模型。';
      } else button('清空本次结果', () => post('reset'), 'text');
      const a = document.createElement('a');
      a.href = 'https://chatgpt.com/settings/usage'; a.target = '_blank'; a.rel = 'noopener noreferrer';
      a.className = 'text'; a.textContent = '在 ChatGPT 管理用量 ↗'; actions.append(a);
    } else if (phase === 'error') {
      notice([reasons[data.reason] || reasons.invalid,
        data.cleanup === 'unconfirmed' ? clearMessages.unconfirmed : ''].filter(Boolean).join(' '),true);
    }
  }
  $('#hint').textContent = hint;
  $('#hint').hidden = !hint;
}
async function refresh() {
  if (stopped || mock || busy) return;
  clearTimeout(polling);
  busy = true;
  try {
    const res = await fetch('/status',{headers:{'X-Harness-UI':csrf},cache:'no-store'});
    if (!res.ok) throw new Error();
    const data = await res.json();
    if (mock || stopped) return;
    if (initialPost && Date.now()-initialPost < 2200 && !['waiting','checking'].includes(data.phase)) {
      polling = setTimeout(refresh,300);
      return;
    }
    initialPost = 0;
    const was = real.phase;
    real = data;
    if (was !== data.phase || (form.hidden && data.phase === 'idle') || data.phase === 'error') draw(real);
    if (data.phase === 'waiting') {
      const secs = Math.max(0, Math.ceil((data.expires-Date.now())/1000));
      $('#hint').textContent = '等待回调 · ' + Math.floor(secs/60) + ' 分 ' + String(secs%60).padStart(2,'0') + ' 秒';
    }
    if (['waiting','checking'].includes(data.phase)) polling = setTimeout(refresh,950);
  } catch {
    if (!mock && !stopped) draw({phase:'error',reason:'local'});
  } finally {busy=false;}
}
async function post(path) {
  clearTimeout(polling);
  initialPost = 0;
  try {
    const res = await fetch('/'+path,{method:'POST',body:new URLSearchParams({csrf})});
    if (path === 'stop' && res.ok) {
      stopped = true; draw({phase:'stopped'});
    } else {
      await refresh();
      if (busy) polling = setTimeout(refresh,200);
    }
  } catch {draw({phase:'error',reason:'local'});}
}
form.addEventListener('submit', () => {
  initialPost = Date.now();
  form.querySelector('button').disabled = true;
  real = {phase:'waiting',expires:Date.now()+300000};
  setTimeout(() => {draw(real);refresh();},100);
});
$('#learn').onclick = () => guide.showModal();
$('#simulate').onclick = () => {mock = true;clearTimeout(polling);draw({phase:'choice'});};
$('#stop').onclick = () => {if(confirm('停止本机演示服务？再次体验需要重新启动。'))post('stop');};
if (location.pathname === '/return') {
  history.replaceState(null,'','/');
  window.close();
}
window.addEventListener('focus',refresh);
window.addEventListener('pageshow',refresh);
refresh();
