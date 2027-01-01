use super::*;
use crate::entities::codex_session::CodexSession;
use std::{path::PathBuf, time::Duration};

#[test]
#[ignore = "isolated X11 gallery QA with GROVE_GALLERY_DIR and import"]
fn gallery_native_capture() {
    struct Stage {
        _view: Entity<CodexView>,
        groups: Vec<Entity<Gallery>>,
        index: usize,
    }
    impl Render for Stage {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .p(rpx(SPACE_3XL))
                .bg(c::BG())
                .text_color(c::FG())
                .font_family(crate::fonts::UI_FAMILY)
                .text_size(rpx(TEXT_BODY))
                .child(self.groups[self.index].clone())
        }
    }
    let _config = crate::settings::lock_test_config();
    let dir = PathBuf::from(std::env::var_os("GROVE_GALLERY_DIR").unwrap());
    assert!(dir.is_absolute());
    gpui_platform::application().with_assets(crate::assets::Assets).run(move|cx| {
        gpui_component::init(cx);
        cx.set_global(crate::settings::SettingsState::new(grove_core::storage::Store::default()));
        crate::fonts::register(cx).unwrap();
        c::sync_component_theme(cx);
        cx.set_reduce_motion(true);
        let mut retained=None;
        let window=cx.open_window(gpui::WindowOptions {
            window_bounds:Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                gpui::point(gpui::px(10.),gpui::px(10.)),gpui::size(gpui::px(760.),gpui::px(870.))
            ))),..Default::default()
        },|w,cx| {
            w.set_window_title("Grove gallery QA");
            let saved=grove_core::provider::SavedSession::empty("gallery-qa".into(),codex::Provider::Codex,String::new(),String::new());
            let session=cx.new(|cx|CodexSession::draft_pending(saved,cx));
            let view=cx.new(|cx| CodexView::new(session,w,cx));
            let rows = dir.join("sunrise.png").exists();
            let fixtures = if rows {
                vec![
                    vec![("sunrise","Sunrise"),("dusk","Dusk")],
                    vec![("terrain","Terrain"),("paper","Paper"),("night","Night")],
                    vec![("elevation","Elevation"),("route","Route"),("phone","Phone")],
                ]
            } else {vec![
                vec![("branch","Checkout · Branch menu")],
                vec![("clean","Clean"),("dirty","3 files changed")],
                vec![("clean","Clean"),("dirty","3 files changed"),("branch","Branch menu"),("more","Local changes menu")],
                vec![("chart","Chart · Median load time | Median load time fell from 760 ms to 420 ms this week. Most of the improvement came after Thursday’s cache change.")],
                vec![("branch","Related · Branch menu")]
            ]};
            let groups=fixtures.into_iter().map(|images| cx.new(|cx| Gallery {
                owner:view.downgrade(),screenshot:None,index:0,width:0.,
                slots:images.into_iter().enumerate().map(|(ordinal,(file,title))| {
                    let path=format!("{file}.png");
                    Slot { ordinal, spec:Preview {start:0,end:0,path:path.clone(),source:path.clone(),alt:title.into()},
                        focus:cx.focus_handle(),state:decoded(fs_err::read(dir.join(path)).unwrap()).unwrap(),can_open:!rows,source_error:None }
                }).collect(),
            })).collect();
            let stage=cx.new(|_|Stage{_view:view,groups,index:0});
            retained=Some(stage.clone());
            cx.new(|cx|gpui_component::Root::new(stage,w,cx).bordered(false))
        }).unwrap();
        let stage=retained.unwrap();
        cx.activate(true);
        cx.spawn(async move|cx|{
            let studies: &[&str] = if dir.join("sunrise.png").exists() { &["covers","maps","mixed"] } else {&["single","pair","series","chart","related"]};
            for (name,width) in [("wide",792.),("narrow",360.)] {
                for (index,study) in studies.iter().enumerate() {
                    cx.update_window(window.into(),|_,w,cx| {
                        stage.update(cx,|stage,cx| { stage.index=index;cx.notify(); });
                        w.resize(gpui::size(gpui::px(width),gpui::px(870.)));
                        w.refresh();
                    }).unwrap();
                    cx.background_executor().timer(Duration::from_millis(400)).await;
                    assert!(std::process::Command::new("import").args(["-window","Grove gallery QA"]).arg(dir.join(format!("gallery-{name}-{study}.png"))).status().unwrap().success());
                }
            }
            cx.update_window(window.into(),|_,window,_|window.remove_window()).unwrap();
            cx.update(|cx|cx.quit());
        }).detach();
    });
}
