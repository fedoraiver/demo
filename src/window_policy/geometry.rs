//! Win32 窗口几何只计算值，供原生桥接与无窗口回归共用。

use super::{HEIGHT_UNIT, MIN_LOGICAL_SIZE, WIDTH_UNIT};

pub(super) const WINDOWS_BASE_DPI: u32 = 96;

// 角拖拽缺少参考时，端点投影的权重是两个轴的比例单位平方。
const HORIZONTAL_PROJECTION_WEIGHT: f64 = (WIDTH_UNIT * WIDTH_UNIT) as f64;
const VERTICAL_PROJECTION_WEIGHT: f64 = (HEIGHT_UNIT * HEIGHT_UNIT) as f64;

/// 外框使用屏幕物理坐标；与 Win32 RECT 的转换仅留在平台桥接内。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Rect {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) right: i32,
    pub(super) bottom: i32,
}

impl Rect {
    /// 返回未扣除边框的物理像素尺寸。
    pub(super) fn outer_size(self) -> PhysicalSize {
        PhysicalSize {
            width: self.right - self.left,
            height: self.bottom - self.top,
        }
    }

    /// 扣除非客户区后得到物理客户区尺寸，保留不足以容纳边框时的负值。
    pub(super) fn client_size(self, margins: Margins) -> PhysicalSize {
        let outer = self.outer_size();
        PhysicalSize {
            width: outer.width - margins.width(),
            height: outer.height - margins.height(),
        }
    }

    fn centered_origin(self, size: PhysicalSize) -> (i32, i32) {
        let outer = self.outer_size();
        (
            self.left + (outer.width - size.width) / 2,
            self.top + (outer.height - size.height) / 2,
        )
    }

    fn centered_with_size(self, size: PhysicalSize) -> Self {
        let (left, top) = self.centered_origin(size);
        Self::from_origin_and_size(left, top, size)
    }

    fn from_origin_and_size(left: i32, top: i32, size: PhysicalSize) -> Self {
        Self {
            left,
            top,
            right: left + size.width,
            bottom: top + size.height,
        }
    }
}

/// Win32 的有符号物理像素尺寸。
#[derive(Clone, Copy)]
pub(super) struct PhysicalSize {
    pub(super) width: i32,
    pub(super) height: i32,
}

impl PhysicalSize {
    /// 将宽度换算为未取整的比例单位，供横向拖拽与拖拽起点共用。
    pub(super) fn horizontal_aspect_units(self) -> f64 {
        self.width as f64 / WIDTH_UNIT as f64
    }

    fn fitting_units(self) -> i32 {
        (self.width / WIDTH_UNIT).min(self.height / HEIGHT_UNIT)
    }
}

/// 用拖边身份决定对边或相对角锚点，不保存额外的全局拖动状态。
#[derive(Clone, Copy, Debug)]
pub(super) enum ResizeEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Margins {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) right: i32,
    pub(super) bottom: i32,
}

impl Margins {
    pub(super) fn width(self) -> i32 {
        self.left + self.right
    }

    pub(super) fn height(self) -> i32 {
        self.top + self.bottom
    }

    /// 从已选定的客户区比例单位和边框计算外框的物理尺寸。
    fn outer_size_for_aspect_units(self, units: i32) -> PhysicalSize {
        PhysicalSize {
            width: units * WIDTH_UNIT + self.width(),
            height: units * HEIGHT_UNIT + self.height(),
        }
    }
}

fn minimum_units(dpi: u32, maximum_units: i32) -> i32 {
    let scale = dpi as f64 / WINDOWS_BASE_DPI as f64;
    let units = (MIN_LOGICAL_SIZE.x as f64 * scale / WIDTH_UNIT as f64)
        .max(MIN_LOGICAL_SIZE.y as f64 * scale / HEIGHT_UNIT as f64)
        .ceil() as i32;
    // 低分辨率工作区容不下逻辑最小尺寸时，优先保留完整可见的窗口。
    units.min(maximum_units)
}

fn available_units(work: Rect, margins: Margins) -> i32 {
    work.client_size(margins).fitting_units().max(1)
}

fn bounded_units(units: i32, dpi: u32, work: Option<Rect>, margins: Margins) -> i32 {
    let maximum = work
        .map(|work| available_units(work, margins))
        .unwrap_or(i32::MAX / WIDTH_UNIT);
    units.clamp(minimum_units(dpi, maximum), maximum)
}

pub(super) fn fit_work_area(work: Rect, margins: Margins) -> Rect {
    let units = available_units(work, margins);
    work.centered_with_size(margins.outer_size_for_aspect_units(units))
}

/// 工作区内的最小外框尺寸和居中的最大外框，使用屏幕物理像素。
pub(super) struct TrackingLimits {
    pub(super) minimum_outer_size: PhysicalSize,
    pub(super) maximum_outer_rect: Rect,
}

/// 小工作区优先容纳窗口，最小拖拽尺寸不能超过显示器可容纳的最大尺寸。
pub(super) fn work_area_tracking_limits(work: Rect, margins: Margins, dpi: u32) -> TrackingLimits {
    let max_units = available_units(work, margins);
    let maximum_outer_rect =
        work.centered_with_size(margins.outer_size_for_aspect_units(max_units));
    let min_units = minimum_units(dpi, max_units);
    TrackingLimits {
        minimum_outer_size: margins.outer_size_for_aspect_units(min_units),
        maximum_outer_rect,
    }
}

pub(super) fn constrain_request(
    rect: Rect,
    margins: Margins,
    dpi: u32,
    work: Option<Rect>,
) -> Rect {
    let units = rect.client_size(margins).fitting_units();
    let units = bounded_units(units, dpi, work, margins);
    let size = margins.outer_size_for_aspect_units(units);
    let (mut left, mut top) = rect.centered_origin(size);
    if let Some(work) = work {
        left = left.clamp(work.left, (work.right - size.width).max(work.left));
        top = top.clamp(work.top, (work.bottom - size.height).max(work.top));
    }
    Rect::from_origin_and_size(left, top, size)
}

pub(super) fn constrain_drag(
    rect: Rect,
    edge: ResizeEdge,
    margins: Margins,
    dpi: u32,
    work: Option<Rect>,
    reference_units: Option<f64>,
) -> Rect {
    let client = rect.client_size(margins);
    let horizontal_units = client.horizontal_aspect_units();
    let vertical_units = client.height as f64 / HEIGHT_UNIT as f64;
    let units = match edge {
        ResizeEdge::Left | ResizeEdge::Right => horizontal_units,
        ResizeEdge::Top | ResizeEdge::Bottom => vertical_units,
        _ => {
            // 角拖拽采用相对拖动起点变化更大的轴；参考不能跟随每次约束更新，否则会反跳。
            if let Some(reference) = reference_units {
                if (horizontal_units - reference).abs() >= (vertical_units - reference).abs() {
                    horizontal_units
                } else {
                    vertical_units
                }
            } else {
                // 窗口查询失败时投影到比例线，不依赖保存的全局拖动状态。
                (horizontal_units * HORIZONTAL_PROJECTION_WEIGHT
                    + vertical_units * VERTICAL_PROJECTION_WEIGHT)
                    / (HORIZONTAL_PROJECTION_WEIGHT + VERTICAL_PROJECTION_WEIGHT)
            }
        }
    };
    let units = bounded_units(units.round() as i32, dpi, work, margins);
    let size = margins.outer_size_for_aspect_units(units);
    // 单边缩放保持对边与另一轴中心；角缩放保持相对角，避免拖左上角时窗口漂移。
    let left = match edge {
        ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft => rect.right - size.width,
        ResizeEdge::Top | ResizeEdge::Bottom => {
            rect.left + (rect.right - rect.left - size.width) / 2
        }
        _ => rect.left,
    };
    let top = match edge {
        ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight => rect.bottom - size.height,
        ResizeEdge::Left | ResizeEdge::Right => {
            rect.top + (rect.bottom - rect.top - size.height) / 2
        }
        _ => rect.top,
    };
    Rect::from_origin_and_size(left, top, size)
}
