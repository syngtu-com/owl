//! 验证静态扩展的依赖边界和资源释放顺序。
//! @author Andersen
use super::*;
use owl_app::{
    ai::{Input, ResponseFuture},
    automation::Dispatcher,
};

use std::{cell::RefCell, path::Path, rc::Rc};

/// 注册阶段禁止访问的模型替身。
struct Fake;
impl Backend for Fake {
    /// 若模块初始化意外触发模型调用则立即中止测试。
    fn execute(&self, _: Input, _: Option<String>) -> ResponseFuture {
        panic!("注册模块不能自动调用模型")
    }
}
/// 以最少的两个必需模块构造可启动的测试宿主。
fn configured() -> DesktopBuilder {
    DesktopBuilder::new(Product::DEVELOPMENT)
        .register(Model(Arc::new(Fake)))
        .register(Capabilities(Arc::new(Local)))
}
/// 用不同编号构造非法标识、版本或依赖的测试模块。
struct Extension<const N: u8>(Contributions);
impl<const N: u8> DesktopModule for Extension<N> {
    /// 标识模块的偏好命名空间和依赖目标，跨版本保持稳定。
    const ID: &'static str = match N {
        0 => "bad name",
        1 => "test.one",
        _ => "test.two",
    };
    /// 声明模块适配的宿主接口版本。
    const API: u16 = if N == 3 { 99 } else { MODULE_API };
    /// 启动前必须已注册的模块标识，默认无前置依赖。
    const REQUIRES: &'static [&'static str] = if N == 2 { &["test.one"] } else { &[] };
    /// 转交本模块提供的扩展项，注册阶段不触发业务操作。
    fn contributions(self) -> Contributions {
        self.0
    }
}

/// 重复服务、无效标识和错误依赖都必须在读库前失败。
#[test]
fn rejects_conflicts_and_invalid_dependencies_before_opening_data() {
    assert!(DesktopBuilder::new(Product::DEVELOPMENT).build().is_err());
    assert!(
        configured()
            .register(Extension::<0>(Default::default()))
            .build()
            .is_err()
    );
    assert!(
        configured()
            .register(Extension::<2>(Default::default()))
            .build()
            .is_err()
    );
    assert!(
        configured()
            .register(Extension::<3>(Default::default()))
            .build()
            .is_err()
    );
    assert!(
        configured()
            .register(Model(Arc::new(Fake)))
            .build()
            .is_err()
    );
    assert!(
        configured()
            .register(Extension::<1>(Contributions {
                policy: Some(Arc::new(Local)),
                ..Default::default()
            }))
            .build()
            .is_err()
    );
    let page = || Contributions {
        settings: Some(SettingsPage {
            label: "测试",
            open: Box::new(|_, _, _| panic!("不可预先创建页面")),
        }),
        ..Default::default()
    };
    assert!(
        configured()
            .register(Extension::<1>(page()))
            .register(Extension::<2>(page()))
            .build()
            .is_err()
    );
}

/// 模拟只能收紧规则与风险判断的扩展。
struct Block;
impl RuleGuard for Block {
    /// 根据测试规则限制实际可执行的自动化操作。
    fn permits(&self, rule: RuleId, _: Source) -> bool {
        rule != RuleId::Translate
    }
}
impl EnterpriseProtection for Block {
    /// 模拟组织策略对本地风险结果追加限制。
    fn restrict(&self, _: &Findings) -> bool {
        true
    }
}

/// 验证规则限制生效时设置页仍未实例化。
#[test]
fn registered_guards_take_effect_and_pages_are_lazy() -> Result<()> {
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    let desktop = configured()
        .register(Extension::<1>(Contributions {
            guard: Some(Arc::new(Block)),
            protection: Some(Arc::new(Block)),
            settings: Some(SettingsPage {
                label: "测试",
                open: Box::new(|_, _, _| panic!("未打开页面")),
            }),
            ..Default::default()
        }))
        .build()?;
    let mut service = AssistantService::new(desktop.backend.clone(), desktop.policy.clone());
    let (pages, _running) = desktop.activate(&db, &mut service)?;
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].id, "test.one");
    assert!(!service.permits_rule(RuleId::Translate, Source::Incoming));
    assert!(service.permits_rule(RuleId::Security, Source::Incoming));
    assert!(service.enterprise_protection().is_none());
    Ok(())
}

/// 验证正常退出和部分启动失败都逆序释放资源。
#[test]
fn lifecycle_unwinds_in_reverse_on_exit_and_on_partial_failure() -> Result<()> {
    let (db, _, _) = Store::open(Path::new(":memory:"))?;
    for fail in [false, true] {
        let seen = Rc::new(RefCell::new(vec![]));
        let hook = |n: i32| {
            let log = seen.clone();
            Contributions {
                start: Some(Box::new(move |_| {
                    log.borrow_mut().push(n);
                    ensure!(!(fail && n == 2), "fixture");
                    Ok(Box::new(move || log.borrow_mut().push(-n)))
                })),
                ..Default::default()
            }
        };
        let app = configured()
            .register(Extension::<1>(hook(1)))
            .register(Extension::<2>(hook(2)))
            .build()?;
        let mut service = AssistantService::new(app.backend.clone(), app.policy.clone());
        let result = app.activate(&db, &mut service);
        assert_eq!(result.is_err(), fail);
        drop(result);
        let expected = if fail {
            vec![1, 2, -1]
        } else {
            vec![1, 2, -2, -1]
        };
        assert_eq!(*seen.borrow(), expected);
    }
    Ok(())
}
