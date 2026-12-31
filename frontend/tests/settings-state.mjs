// 仅在内存中模拟偏好回读，不启动监听服务或调用真实宿主。@author Andersen
import { test } from "node:test";
import assert from "node:assert/strict";
import { createServer } from "vite";

test("较早的回读不能回滚新设置，后发请求失败仍可使用成功快照", async (t) => {
  const server = await createServer({
    configFile: false,
    server: { middlewareMode: true, ws: false, watch: null },
    optimizeDeps: { noDiscovery: true },
  });
  t.after(() => server.close());
  const state = await server.ssrLoadModule("/src/app/state.ts");
  const { desktop } = await server.ssrLoadModule("/src/platform/commands.ts");
  const requests = [];
  desktop.initial = () => {
    const pending = Promise.withResolvers();
    requests.push(pending);
    return pending.promise;
  };
  // applyInitial 只需设置文档语言和文字方向。
  globalThis.document = { documentElement: {} };
  t.after(() => delete globalThis.document);
  const snapshot = (enabled) => ({
    lang: "zh",
    accounts: [{ key: "team", link: { enabled } }],
  });
  const first = state.reload();
  const second = state.reload();
  requests[1].resolve(snapshot(false));
  await second;
  requests[0].resolve(snapshot(true));
  await first;
  assert.equal(state.initial.value.accounts[0].link.enabled, false);
  const third = state.reload();
  const fourth = state.reload();
  requests[3].reject(new Error("模拟回读失败"));
  await assert.rejects(fourth);
  requests[2].resolve(snapshot(true));
  await third;
  assert.equal(state.initial.value.accounts[0].link.enabled, true);
});
