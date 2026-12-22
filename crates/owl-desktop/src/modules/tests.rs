use super::*;
use owl_app::{
    ai::{Input, ResponseFuture},
    automation::Dispatcher,
};
use owl_license::Local;
use std::{cell::RefCell, path::Path, rc::Rc};

struct Fake;
impl Backend for Fake {
    fn execute(&self, _: Input, _: Option<String>) -> ResponseFuture {
        panic!("注册模块不能自动调用模型")
    }
}
fn configured() -> DesktopBuilder {
    DesktopBuilder::new(Product::OFFICIAL)
        .register(Model(Arc::new(Fake)))
        .register(Entitlements(Arc::new(Local)))
}
struct Extension<const N: u8>(Contributions);
impl<const N: u8> DesktopModule for Extension<N> {
    const ID: &'static str = match N {
        0 => "bad name",
        1 => "test.one",
        _ => "test.two",
    };
    const API: u16 = if N == 3 { 99 } else { MODULE_API };
    const REQUIRES: &'static [&'static str] = if N == 2 { &["test.one"] } else { &[] };
    fn contributions(self) -> Contributions {
        self.0
    }
}

#[test]
fn rejects_conflicts_and_invalid_dependencies_before_opening_data() {
    assert!(DesktopBuilder::new(Product::OFFICIAL).build().is_err());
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

struct Block;
impl RuleGuard for Block {
    fn permits(&self, rule: RuleId, _: Source) -> bool {
        rule != RuleId::Translate
    }
}
impl EnterpriseProtection for Block {
    fn restrict(&self, _: &Findings) -> bool {
        true
    }
}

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
