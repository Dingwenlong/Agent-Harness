# 个人 Harness · ChatGPT 套餐授权演示

此演示只验证登录身份和套餐使用权限。它不查询模型或余额，不发送推理请求，也不读取现有的 Codex、ChatGPT 或其他客户端凭据。它独立于正式应用，以 Node.js 内置 HTTP 与密码学接口演示 [Phase 1 授权契约](../../docs/v2/phase-1/provider-auth.md) 的一部分。

## 在本机启动

使用 Node.js 24，在仓库根目录运行以下命令，无需安装依赖。

```powershell
node demos/chatgpt-plan/server.mjs
```

在同一台电脑的浏览器打开 [本机演示](http://127.0.0.1:4187/)。端口已占用时可在命令末尾加一个可用端口号，使用终端输出的地址。页面底部可停止演示，也可在启动终端按 Ctrl+C。服务仅监听本机回环地址，两小时无操作后退出。

## 两种体验

- **免登录，体验模拟流程**。在本机查看同意、仅登录及拒绝三种结果。页面始终标示模拟状态，不会向 OpenAI 发请求。
- **Continue with ChatGPT**。会打开新的官方授权标签页。仅在官方页面登录和判断是否同意。本机不会索要密码、验证码、API Key 或粘贴令牌。请使用同一台设备完成授权。若账号、地区或本应用当前不支持该渠道，可取消等待。每次授权等待 5 分钟。

## 回执如何判断

1. 本机生成 state、nonce 与 PKCE，先在独立的随机端口等待回调。首次使用动态客户端注册，再次授权使用已签发的客户端 ID。
2. 浏览器返回时检查状态和注册绑定。本机按 OpenAI 的发现信息换码并用官方公钥检查 ID token 的签名、签发方、受众、时限及 nonce。
3. 仅以换码响应实际授予的 `chatgpt.tokens.use.direct` 为套餐权限依据。可展开「查看套餐授权依据」查看判定。身份通过不代表套餐已授权，授权通过也不代表有余额或实际推理可用。
4. 演示只展示一次性回执。核验后丢弃令牌，若收到刷新令牌则尝试向官方撤销本次可续期会话。撤销未确认、授权过程中断或浏览器提示异常时，可在 ChatGPT 设置中检查并断开应用。清空回执仅清除界面结果。演示不取消订阅，也不代表删除了服务端的客户端注册。

真实流程开始后，在当前用户的应用数据目录 `AgentHarness/PlanDemo` 下保留随机主机标识。身份核验成功后另存该账号的客户端注册 ID 和不可逆校验摘要，供同一账号再次授权。不会保存姓名、邮箱、授权码或任何令牌。此演示按单个注册账号设计，换账号时不会覆盖旧注册。请勿对外暴露或转发本地端口。

## 本机自检

```powershell
node --test demos/chatgpt-plan/oauth.test.mjs demos/chatgpt-plan/server.test.mjs
```

测试使用临时签名密钥和模拟服务，覆盖真实协议形状和回环 HTTP 行为，不代表真实账号已授权。官方资料见 [注册与登录](https://developers.openai.com/siwc/token-sharing-open-source/sign-in)、[会话与撤销](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)和[授权按钮及图标规范](https://developers.openai.com/siwc/website)。按钮图标来自 OpenAI 的[官方登录素材](https://developers.openai.com/assets/siwc/sign-in-buttons/chatgpt-logo-white.svg)。
