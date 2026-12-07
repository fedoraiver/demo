//! 检查器的无窗口回归。

#[cfg(feature = "inspector")]
#[test]
fn inspector_context_follows_recreated_ui_cameras() {
    use bevy::{asset::AssetPlugin, prelude::*, shader::Shader};
    use bevy_inspector_egui::bevy_egui::PrimaryEguiContext;

    let mut app = App::new();
    // 安装真实插件验证 Observer 注册。Egui 构建需要着色器资产存储。
    app.add_plugins(AssetPlugin::default())
        .init_asset::<Shader>()
        .add_plugins(super::InspectorPlugin);
    assert!(
        app.world_mut()
            .query_filtered::<&Name, With<Observer>>()
            .iter(app.world())
            .any(|name| name.as_str() == "Attach inspector to default UI camera")
    );
    let other_camera = app.world_mut().spawn(Camera3d::default()).id();
    let old_camera = app
        .world_mut()
        .spawn((Camera3d::default(), IsDefaultUiCamera))
        .id();
    assert!(app.world().get::<PrimaryEguiContext>(old_camera).is_some());

    app.world_mut().despawn(old_camera);
    let new_camera = app
        .world_mut()
        .spawn((Camera3d::default(), IsDefaultUiCamera))
        .id();
    assert!(app.world().get::<PrimaryEguiContext>(new_camera).is_some());
    assert!(
        app.world()
            .get::<PrimaryEguiContext>(other_camera)
            .is_none()
    );
}
