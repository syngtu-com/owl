# 桌面模块开发

产品入口使用 `DesktopBuilder::new(product).register(...).run()` 静态组装。模块采用 Rust Trait，编译时确定可用实现。扩展属于受信任的进程内代码，接口约束不能替代进程隔离。

## 注册

在产品入口实现 `DesktopModule`，使用稳定的反向域名式 ID。每段以小写字母开头，后续允许小写字母、数字和短横线，总长最多 80 字节。将依赖列在 `REQUIRES`，先注册依赖，再注册使用方。当前接口为第 1 版，有独立发布周期的模块应显式声明 `API`。构建时检查接口版本、依赖顺序、标识冲突和单例数量。构造贡献描述时不应产生副作用。

```rust
use owl_desktop::{Contributions, DesktopModule, RuleGuard, RuleId, Source};
use std::sync::Arc;

struct LocalReports;
impl RuleGuard for LocalReports {
    fn permits(&self, rule: RuleId, source: Source) -> bool {
        !(source == Source::Scheduled && rule == RuleId::Weekly)
    }
}
impl DesktopModule for LocalReports {
    const ID: &'static str = "example.manual-weekly";
    const API: u16 = 1;
    const REQUIRES: &'static [&'static str] = &["owl.model"];

    fn contributions(self) -> Contributions {
        Contributions { guard: Some(Arc::new(self)), ..Default::default() }
    }
}
```

此示例将周报限制为手动生成，默认未注册。统一入口注册模型与本地能力策略。完整测试见 [注册验证](../crates/owl-desktop/src/modules/tests.rs) 和 [自动化集成测试](../crates/owl-app/tests/automations.rs)。

## 扩展边界

| 贡献项 | 用途与限制 |
| --- | --- |
| backend | 必须恰好有一个模型后端。需要多供应商时由后端负责路由，沿用现有计量和权限入口 |
| policy | 必须恰好有一个本地能力策略实现。无法授予用户未允许的操作 |
| guard | 按规则和来源收紧执行，多个模块取交集。收件、附件工作流和报告执行前检查，恢复审批时重新检查。仅覆盖进入步骤授权的规则，不能代替发送确认和重试边界 |
| protection | 可选的组织风险策略，最多一个。需要 EnterpriseSecurity 能力和用户已授权的安全步骤。只读检测特征，只能追加组织风险 |
| settings | [SettingsPage](../crates/owl-desktop/src/modules.rs) 提供名称和返回文字的工厂函数，参数为模块偏好、产品和字符串上下文。注册描述不会自动产生 Vue 页面。产品内置页面由[前端设置注册表](../frontend/src/features/settings/registry.ts)维护，模块不能注入前端代码 |
| start | 按注册顺序启动，返回同步清理函数。退出或后续模块启动失败时逆序释放，失败模块应自行回收未交付资源。避免阻塞 UI，应自行停止后台任务 |

模块仅获得自身的 ModulePreferences。可异步加载、保存、清除一份非敏感 JSON，最多 64 KiB。沿用应用数据库队列及迁移路径。模块 ID 变化会更换配置键，数据结构升级需带版本并兼容旧值。认证材料仍须经系统凭据库处理。

## 后续演进

需要更多导航区域时，先将挂载位置、排序和页面生命周期抽象为公共契约。新增工具或 Skill 必须先实现权限清单、审批恢复、执行记录、预算和越权测试。不要向扩展提供任意 SQL、邮箱明文、任意执行模型工具或直接投递邮件的通道。

Owl 在[桌面入口](../src/main.rs)注册模块。扩展需在每次操作前复核用户授权与规则范围。保留邮件、导出和基础功能，敏感服务在服务端再次验证。变更发行标识、凭据或更新路径需要单独迁移和回退测试。
