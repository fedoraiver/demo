//! 无窗口验证主窗口配置与平台尺寸约束。

use super::*;

#[test]
fn primary_window_has_supported_aspect_and_minimum_size() {
    let window = primary_window();
    assert_eq!(window.title, "Grey-boxing");
    assert_eq!(
        window.resolution.physical_width() * 9,
        window.resolution.physical_height() * 16
    );
    assert_eq!(window.resize_constraints.min_width, 960.0);
    assert_eq!(window.resize_constraints.min_height, 540.0);
    assert_eq!(window.mode, bevy::window::WindowMode::Windowed);
}

#[test]
fn headless_policy_does_not_require_native_window_or_create_one() {
    use bevy::{
        ecs::schedule::SingleThreadedExecutor,
        log::{tracing, tracing_subscriber},
    };
    use std::{fs, path::PathBuf};

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, WindowPolicyPlugin))
        .edit_schedule(Startup, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    let entity = app
        .world_mut()
        .spawn((primary_window(), PrimaryWindow))
        .id();
    let directory =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../../tmp");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("window-policy-test-{}.log", uuid::Uuid::new_v4()));
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(fs::File::create_new(&path).unwrap())
        .finish();
    tracing::subscriber::with_default(subscriber, || app.update());
    let logs = fs::read_to_string(&path).unwrap();
    fs::remove_file(path).unwrap();
    assert!(
        logs.lines().any(|line| {
            line.contains("Window policy initialized")
                && line.contains("initial_width=1280")
                && line.contains("initial_height=720")
                && line.contains("min_width=960")
                && line.contains("min_height=540")
        }),
        "{logs}"
    );
    assert_eq!(
        app.world()
            .get::<Window>(entity)
            .unwrap()
            .resolution
            .physical_size(),
        INITIAL_SIZE
    );
    assert_eq!(
        app.world_mut().query::<&Window>().iter(app.world()).count(),
        1
    );
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn failed_native_installation_record_is_scoped_to_the_window_entity() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, WindowPolicyPlugin));
    let window = app
        .world_mut()
        .spawn((primary_window(), PrimaryWindow))
        .id();
    // 模拟此前失败留下的记录，使用实际 PreUpdate 验证实体销毁后的清理。
    app.world_mut()
        .non_send_mut::<NativePolicies>()
        .failed
        .insert(window);
    app.update();
    assert!(
        app.world()
            .non_send::<NativePolicies>()
            .failed
            .contains(&window)
    );
    app.world_mut().despawn(window);
    app.update();
    assert!(app.world().non_send::<NativePolicies>().failed.is_empty());
}

mod geometry_tests {
    use super::super::geometry::*;
    use super::super::{HEIGHT_UNIT, MIN_LOGICAL_SIZE, WIDTH_UNIT};

    const MARGINS: Margins = Margins {
        left: 8,
        top: 31,
        right: 8,
        bottom: 8,
    };

    fn assert_aspect(rect: Rect) {
        let width = rect.right - rect.left - MARGINS.width();
        let height = rect.bottom - rect.top - MARGINS.height();
        assert_eq!(width * HEIGHT_UNIT, height * WIDTH_UNIT);
    }

    #[test]
    fn drag_edges_and_corners_keep_opposite_anchors() {
        let proposed = Rect {
            left: 100,
            top: 200,
            right: 1468,
            bottom: 1024,
        };
        for edge in [
            ResizeEdge::Left,
            ResizeEdge::Right,
            ResizeEdge::Top,
            ResizeEdge::Bottom,
            ResizeEdge::TopLeft,
            ResizeEdge::TopRight,
            ResizeEdge::BottomLeft,
            ResizeEdge::BottomRight,
        ] {
            let result = constrain_drag(proposed, edge, MARGINS, 96, None, Some(80.0));
            assert_aspect(result);
            if matches!(
                edge,
                ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft
            ) {
                assert_eq!(result.right, proposed.right);
            }
            if matches!(
                edge,
                ResizeEdge::Right | ResizeEdge::TopRight | ResizeEdge::BottomRight
            ) {
                assert_eq!(result.left, proposed.left);
            }
            if matches!(
                edge,
                ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight
            ) {
                assert_eq!(result.bottom, proposed.bottom);
            }
            if matches!(
                edge,
                ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight
            ) {
                assert_eq!(result.top, proposed.top);
            }
            if matches!(edge, ResizeEdge::Left | ResizeEdge::Right) {
                assert!((result.top + result.bottom - proposed.top - proposed.bottom).abs() <= 1);
            }
            if matches!(edge, ResizeEdge::Top | ResizeEdge::Bottom) {
                assert!((result.left + result.right - proposed.left - proposed.right).abs() <= 1);
            }
        }
    }

    #[test]
    fn minimum_client_size_scales_with_dpi_and_stays_exact() {
        let tiny = Rect {
            left: 100,
            top: 100,
            right: 200,
            bottom: 200,
        };
        for dpi in [96, 120, 144, 168, 192] {
            let result = constrain_drag(
                tiny,
                ResizeEdge::BottomRight,
                MARGINS,
                dpi,
                None,
                Some(80.0),
            );
            assert_aspect(result);
            assert!(
                (result.right - result.left - MARGINS.width()) as f64
                    >= MIN_LOGICAL_SIZE.x as f64 * dpi as f64 / 96.0
            );
            assert!(
                (result.bottom - result.top - MARGINS.height()) as f64
                    >= MIN_LOGICAL_SIZE.y as f64 * dpi as f64 / 96.0
            );
        }
    }

    #[test]
    fn corner_drag_can_shrink_by_either_single_axis() {
        let current = Rect {
            left: 100,
            top: 200,
            right: 100 + 80 * WIDTH_UNIT + MARGINS.width(),
            bottom: 200 + 80 * HEIGHT_UNIT + MARGINS.height(),
        };
        for edge in [
            ResizeEdge::TopLeft,
            ResizeEdge::TopRight,
            ResizeEdge::BottomLeft,
            ResizeEdge::BottomRight,
        ] {
            for horizontal in [true, false] {
                let mut proposed = current;
                if horizontal {
                    if matches!(edge, ResizeEdge::TopLeft | ResizeEdge::BottomLeft) {
                        proposed.left += WIDTH_UNIT;
                    } else {
                        proposed.right -= WIDTH_UNIT;
                    }
                } else if matches!(edge, ResizeEdge::TopLeft | ResizeEdge::TopRight) {
                    proposed.top += HEIGHT_UNIT;
                } else {
                    proposed.bottom -= HEIGHT_UNIT;
                }
                let result = constrain_drag(proposed, edge, MARGINS, 96, None, Some(80.0));
                assert_aspect(result);
                assert_eq!(
                    result.right - result.left - MARGINS.width(),
                    79 * WIDTH_UNIT
                );
                assert_eq!(
                    result.bottom - result.top - MARGINS.height(),
                    79 * HEIGHT_UNIT
                );
            }
        }
    }

    #[test]
    fn repeated_corner_drag_requests_shrink_without_feedback_growth() {
        let start = Rect {
            left: 100,
            top: 200,
            right: 100 + 80 * WIDTH_UNIT + MARGINS.width(),
            bottom: 200 + 80 * HEIGHT_UNIT + MARGINS.height(),
        };
        for edge in [
            ResizeEdge::TopLeft,
            ResizeEdge::TopRight,
            ResizeEdge::BottomLeft,
            ResizeEdge::BottomRight,
        ] {
            for horizontal in [true, false] {
                let mut previous_units = 80;
                for pixels in [16, 18, 24, 32, 48, 64] {
                    let mut proposed = start;
                    if horizontal {
                        if matches!(edge, ResizeEdge::TopLeft | ResizeEdge::BottomLeft) {
                            proposed.left += pixels;
                        } else {
                            proposed.right -= pixels;
                        }
                    } else if matches!(edge, ResizeEdge::TopLeft | ResizeEdge::TopRight) {
                        proposed.top += pixels;
                    } else {
                        proposed.bottom -= pixels;
                    }
                    let result = constrain_drag(proposed, edge, MARGINS, 96, None, Some(80.0));
                    assert_aspect(result);
                    let units = (result.right - result.left - MARGINS.width()) / WIDTH_UNIT;
                    assert!(
                        units <= previous_units,
                        "corner drag grew from {previous_units} to {units}"
                    );
                    previous_units = units;
                }
                assert!(previous_units < 80);
            }
        }
    }

    #[test]
    fn expansion_and_snap_fit_non_widescreen_work_areas() {
        for work in [
            Rect {
                left: 0,
                top: 0,
                right: 1440,
                bottom: 860,
            },
            Rect {
                left: -1200,
                top: 0,
                right: 0,
                bottom: 1920,
            },
            Rect {
                left: 0,
                top: 0,
                right: 800,
                bottom: 560,
            },
        ] {
            let expanded = fit_work_area(work, MARGINS);
            let snap = constrain_request(work, MARGINS, 144, Some(work));
            for rect in [expanded, snap] {
                assert_aspect(rect);
                assert!(rect.left >= work.left && rect.top >= work.top);
                assert!(rect.right <= work.right && rect.bottom <= work.bottom);
                let repeated = constrain_request(rect, MARGINS, 144, Some(work));
                assert_eq!(
                    [rect.left, rect.top, rect.right, rect.bottom],
                    [repeated.left, repeated.top, repeated.right, repeated.bottom]
                );
            }
        }
    }

    #[test]
    fn corner_drag_without_reference_rounds_projection_and_size_requests_fit() {
        // 横纵轴各有 80.5 和 77 个比例单位，角拖投影取 80，尺寸请求按短轴取 77。
        let proposed = Rect {
            left: -1500,
            top: -50,
            right: -196,
            bottom: 682,
        };
        let dragged = constrain_drag(proposed, ResizeEdge::BottomRight, MARGINS, 96, None, None);
        assert_eq!(
            dragged,
            Rect {
                right: -204,
                bottom: 709,
                ..proposed
            }
        );

        let requested = constrain_request(proposed, MARGINS, 96, None);
        assert_eq!(
            requested,
            Rect {
                left: -1472,
                right: -224,
                ..proposed
            }
        );
    }

    #[test]
    fn tracking_limits_match_maximize_and_size_constraints() {
        let roomy = Rect {
            left: -1600,
            top: 75,
            right: 0,
            bottom: 1000,
        };
        let cramped = Rect {
            right: 800,
            bottom: 560,
            ..Default::default()
        };
        // 119 DPI 时最小尺寸向上取到 75 个比例单位。小工作区最多容纳 49 个单位。
        for (work, minimum) in [(roomy, (1216, 714)), (cramped, (800, 480))] {
            let limits = work_area_tracking_limits(work, MARGINS, 119);
            assert_eq!(limits.maximum_outer_rect, fit_work_area(work, MARGINS));
            let tracked = limits.minimum_outer_size;
            assert_eq!((tracked.width, tracked.height), minimum);

            let tiny = Rect {
                right: work.left + 50,
                bottom: work.top + 50,
                ..work
            };
            let requested = constrain_request(tiny, MARGINS, 119, Some(work)).outer_size();
            assert_eq!((requested.width, requested.height), minimum);
        }
    }

    #[test]
    fn work_area_smaller_than_margins_keeps_at_least_one_aspect_unit() {
        let tiny = Rect {
            right: 8,
            bottom: 8,
            ..Default::default()
        };
        let client = tiny.client_size(MARGINS);
        assert_eq!((client.width, client.height), (-8, -31));
        let fitted = fit_work_area(tiny, MARGINS).client_size(MARGINS);
        assert_eq!((fitted.width, fitted.height), (WIDTH_UNIT, HEIGHT_UNIT));
    }
}

#[cfg(target_os = "macos")]
mod macos_tests {
    use objc2_foundation::NSSize;

    use super::super::macos::fit_size;

    #[test]
    fn work_area_fit_keeps_aspect_on_wide_and_tall_screens() {
        for available in [
            NSSize::new(1920.0, 1055.0),
            NSSize::new(1512.0, 930.0),
            NSSize::new(2560.0, 1055.0),
            NSSize::new(720.0, 1280.0),
        ] {
            let size = fit_size(available);
            assert_eq!(size.width * 9.0, size.height * 16.0);
            assert!(size.width <= available.width && size.height <= available.height);
            assert!(size.width + 16.0 > available.width || size.height + 9.0 > available.height);
        }
    }
}
