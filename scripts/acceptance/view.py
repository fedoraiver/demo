"""以主窗口的键鼠消息验证观察方向、移动和街区边界。"""

import json
import math
from time import monotonic

from driver import ROOT, TYPES, assert_that, run
from gameplay import (
    camera_sample, camera_view, look_relative, motion, position, prepare_edge_start,
    session_entities, start_session, state, streamed_buildings,
)


CASES = {
    "PHYS-02.relative_yaw_pitch": "单轴鼠标位移按当前灵敏度和纵轴配置改变视角及相机实际朝向。",
    "PHYS-02.pitch_limits": "两侧俯仰分别止于 +85° 和 -85°，确认重复输入被消费后仍在边界。",
    "VIEW-01.wasd": "W、A、S、D 产生对应移动意图及相对视线的水平位移，松键后停止。",
    "VIEW-05.edge_wall_and_restart": "出生点只装配附近建筑瓦片，移至街区边缘会卸载远处瓦片。持续移动被挡在地形内，重开恢复初始场景。",
    "VIEW-06.district_map": "M 开关地图并切换鼠标归属，滚轮连续改变比例与俯角，人物标记随移动更新。",
    "VIEW-07.ghost_flight": "Alt 切换幽灵模式，按键与视线控制飞行，穿过边界后可恢复落地。",
}

GHOST_MODE = "demo_acceptance::character::components::GhostMode"
MAP_OVERLAY = "demo_acceptance::ui::map::MapOverlay"
MAP_VIEW = "demo_acceptance::ui::map::MapView"
MAP_PLAYER_MARKER = "demo_acceptance::ui::map::MapPlayerMarker"
MAP_RELIEF_CAMERA = "demo_acceptance::ui::map_relief::MapReliefCamera"
MAP_ROADS_NAME = "Shinjuku relief roads"
VISIBILITY = "bevy_camera::visibility::Visibility"
MOUSE_WHEEL = "bevy_input::mouse::MouseWheel"
ANGLE_TOLERANCE = 0.005
PITCH_LIMIT_TOLERANCE = 0.001
CAPTURE_POSITION_TOLERANCE_M = 0.05
EDGE_CONTACT_DISTANCE_M = 0.6
EDGE_STOP_SPEED_MPS = 0.10
EDGE_STOP_DRIFT_M = 0.05
EDGE_HOLD_SECONDS = 0.25
MAP_TEST_WALK_M = 14.0
MAP_VIEW_TOLERANCE_M = 0.10
MAP_ZOOM_FACTOR_PER_LINE = 1.2
MAP_TRANSITION_SPAN_M = 3_000.0
MAP_NEAR_SPAN_M = 1_100.0
MAP_NEAR_TILT_DEG = 50.0


def yaw_matches(actual, expected):
    return abs(math.remainder(actual - expected, math.tau)) < ANGLE_TOLERANCE


def reaches_angles(sample, yaw, pitch):
    view = sample["view"]
    return yaw_matches(view["yaw"], yaw) and abs(view["pitch"] - pitch) < ANGLE_TOLERANCE


def capture_observation(game, evidence, name, *, expected, read_state, stable, trigger=None):
    """记录截取窗口画面前后的状态，供逐张核对关键画面。"""
    observation = {"expected": expected, "capture_status": "unavailable", "review_status": "unverified"}
    if trigger is not None:
        observation["trigger"] = trigger
    evidence.setdefault("visual_observations", {})[name] = observation
    try:
        observation["before"] = read_state()
        observation["screenshot"] = game.screenshot(f"view-{name}.png")
        observation["after"] = read_state()
    except (Exception, KeyboardInterrupt) as error:
        observation["error"] = str(error) or type(error).__name__
        raise
    if stable(observation["before"], observation["after"]):
        observation.update(capture_status="ready", review_status="pending")
    else:
        observation["capture_status"] = "unstable"


def stable_view(before, after):
    from_camera, to_camera = before["camera"], after["camera"]
    from_body, to_body = before["character"], after["character"]
    return (before["app_state"] == after["app_state"]
            and before["window_focused"] and after["window_focused"]
            and math.dist(from_camera["forward"], to_camera["forward"]) < ANGLE_TOLERANCE
            and math.dist(from_camera["translation"], to_camera["translation"]) < CAPTURE_POSITION_TOLERANCE_M
            and math.dist(from_body["position"], to_body["position"]) < CAPTURE_POSITION_TOLERANCE_M
            and from_body["grounded"] == to_body["grounded"]
            and from_body["movement"] == to_body["movement"] == [0, 0])


def observe_view(game, character, camera, evidence, name, *, expected, view, app_state="Running", trigger=None):
    def read_state():
        window = game.get(game.window, TYPES["window"])[TYPES["window"]]
        return {
            "window_focused": window["focused"],
            "app_state": game.resource(TYPES["app_state"]),
            "camera": {"entity": camera, **camera_sample(game, camera)},
            "character": {"entity": character, **motion(game, character, include_intent=True)},
        }

    def matches_checkpoint(before, after):
        return (before["app_state"] == app_state
                and reaches_angles(before["camera"], view["yaw"], view["pitch"])
                and reaches_angles(after["camera"], view["yaw"], view["pitch"])
                and stable_view(before, after))

    capture_observation(game, evidence, name, expected=expected, read_state=read_state,
                        stable=matches_checkpoint, trigger=trigger)


def wait_for_standing(game, character):
    def standing():
        current = motion(game, character)
        return current["grounded"] and math.hypot(*current["velocity"]) < 0.10

    game.wait(standing, "截图前角色接地停稳")


def check_relative_look(game, character, camera, sensitivity, pitch_sign, evidence):
    wait_for_standing(game, character)
    aim(game, camera, 0.0, 0.0, sensitivity, pitch_sign)
    observe_view(game, character, camera, evidence, "look-before",
                 expected="默认平视下，城市场景和至少一只灰盒箱体可见。",
                 view={"yaw": 0.0, "pitch": 0.0})
    before = camera_sample(game, camera)
    evidence["motions"] = steps = []
    shots = (
        ("look-horizontal", 0.16 / sensitivity, 0.0, "水平输入后，箱体在画面中向左移动，镜头俯仰保持。"),
        ("look-vertical", 0.0, 0.11 / sensitivity,
         f"垂直输入后，远处景物随相机俯仰向{'上' if pitch_sign > 0 else '下'}移动。"),
    )
    for name, dx, dy, expected in shots:
        yaw = (before["view"]["yaw"] - dx * sensitivity) % math.tau
        pitch = before["view"]["pitch"] + dy * sensitivity * pitch_sign
        forward = [-math.sin(yaw) * math.cos(pitch), -math.sin(pitch), -math.cos(yaw) * math.cos(pitch)]
        step = {"before": before, "delta": [dx, dy], "expected_angles": [yaw, pitch],
                "expected_forward": forward}
        steps.append(step)

        def reached(sample):
            step["observed"] = sample
            return reaches_angles(sample, yaw, pitch)

        after = look_relative(game, camera, [dx, dy], reached=reached,
                              description="单轴鼠标位移改变对应视角")
        assert_that(math.dist(after["forward"], forward) < ANGLE_TOLERANCE,
                    "相机实际朝向与鼠标输入对应的角度不一致")
        observe_view(game, character, camera, evidence, name, expected=expected, view=after["view"],
                     trigger={"mouse_delta": [dx, dy]})
        before = after


def check_pitch_limits(game, camera, sensitivity, pitch_sign, evidence):
    limit = math.radians(85)
    evidence["observed"] = steps = []
    for target in (limit, -limit):
        dy = math.copysign(2 * limit + 0.1, target) * pitch_sign / sensitivity
        step = {"target": target, "first_delta": [0.0, dy], "repeated_delta": [0.03 / sensitivity, dy]}
        steps.append(step)

        def clamped(sample):
            step["first"] = sample
            return abs(sample["view"]["pitch"] - target) < PITCH_LIMIT_TOLERANCE

        observed = look_relative(
            game, camera, step["first_delta"], reached=clamped,
            description=f"俯仰停在 {math.degrees(target):.0f}°",
        )
        expected_yaw = (observed["view"]["yaw"] - 0.03) % math.tau

        # BRP 可以在同一帧处理写入和读取。用同一条消息带来的偏航变化确认二次输入已消费。
        def repeated_motion_applied(sample):
            step["repeated"] = sample
            return yaw_matches(sample["view"]["yaw"], expected_yaw)

        final = look_relative(
            game, camera, step["repeated_delta"], reached=repeated_motion_applied,
            description="边界处的重复鼠标输入已经消费",
        )
        assert_that(abs(final["view"]["pitch"] - target) < PITCH_LIMIT_TOLERANCE,
                    "继续向边界输入改变了俯仰限制")


def aim(game, camera, yaw, pitch, sensitivity, pitch_sign):
    before = camera_view(game, camera)
    dx = math.remainder(before["yaw"] - yaw, math.tau) / sensitivity
    dy = (pitch - before["pitch"]) * pitch_sign / sensitivity
    return look_relative(game, camera, [dx, dy], reached=lambda sample: reaches_angles(sample, yaw, pitch),
                         description="鼠标转向达到目标角度")


def check_wasd(game, character, camera, facing, evidence):
    yaw = facing["view"]["yaw"]
    forward = (-math.sin(yaw), -math.cos(yaw))
    right = (math.cos(yaw), -math.sin(yaw))
    directions = {
        "KeyW": ([0, 1], forward),
        "KeyA": ([-1, 0], (-right[0], -right[1])),
        "KeyS": ([0, -1], (-forward[0], -forward[1])),
        "KeyD": ([1, 0], right),
    }
    appearances = {
        "KeyW": ("wasd-w-stopped", "沿视线前进后，靠近的可见箱体变大，俯仰保持。"),
        "KeyA": ("wasd-a-stopped", "向左横移后，箱体相对上一张画面向右移动，镜头朝向保持。"),
    }
    evidence.update(facing=facing, movement={})
    observe_view(game, character, camera, evidence, "wasd-before",
                 expected="移动前，斜向观察场景时可用可见的箱体比较位移。", view=facing["view"])
    for key, (intent, (x_direction, z_direction)) in directions.items():
        start = motion(game, character)["position"]
        step = {"start": start, "expected_intent": intent, "expected_direction": [x_direction, z_direction]}
        evidence["movement"][key] = step

        def moves_in_direction():
            current = motion(game, character, include_intent=True)
            dx = current["position"][0] - start[0]
            dz = current["position"][2] - start[2]
            projected = dx * x_direction + dz * z_direction
            perpendicular = abs(dx * z_direction - dz * x_direction)
            step.update(observed=current, projection=projected, perpendicular=perpendicular)
            return current["movement"] == intent and projected >= 0.22 and perpendicular < projected * 0.35

        with game.hold_key(key):
            game.wait(moves_in_direction, f"{key} 产生对应意图及水平位移", timeout=4)

        def stopped():
            current = motion(game, character, include_intent=True)
            step["after_release"] = current
            x_velocity, _, z_velocity = current["velocity"]
            return current["movement"] == [0, 0] and math.hypot(x_velocity, z_velocity) < 0.10

        game.wait(stopped, f"松开 {key} 后意图归零并停止", timeout=4)
        step["yaw_after_release"] = camera_view(game, camera)["yaw"]
        assert_that(yaw_matches(step["yaw_after_release"], yaw), f"{key} 改变了镜头偏航")
        if key in appearances:
            name, expected = appearances[key]
            observe_view(game, character, camera, evidence, name, expected=expected, view=facing["view"],
                         trigger={"key": key})


def check_edge_wall(game, character, ground, evidence):
    prepare_edge_start(game, character, ground, evidence)
    boundary_z = evidence["fixture"]["edge"]["boundary_z"]
    stopped_since = None
    stopped_z = None

    def stays_blocked():
        nonlocal stopped_since, stopped_z
        current = motion(game, character, include_intent=True)
        evidence["last_sample"] = current
        z = current["position"][2]
        assert_that(z <= boundary_z, f"角色越过街区边缘：Z = {z:.3f}，边缘 = {boundary_z:.3f}")
        if (boundary_z - z > EDGE_CONTACT_DISTANCE_M or not current["grounded"]
                or current["movement"] != [0, -1] or abs(current["velocity"][2]) >= EDGE_STOP_SPEED_MPS):
            stopped_since = None
            return None

        now = monotonic()
        if stopped_since is None or abs(z - stopped_z) > EDGE_STOP_DRIFT_M:
            stopped_since = now
            stopped_z = z
            evidence["blocked_since"] = current
        elif now - stopped_since >= EDGE_HOLD_SECONDS:
            return {"sample": current, "duration_seconds": now - stopped_since}
        return None

    with game.hold_key("KeyS"):
        evidence["blocked"] = game.wait(stays_blocked, "持续按 S 时角色在边缘接地并停止向外移动", timeout=15)


def map_ui_geometry(game, name):
    rows = game.query(TYPES["name"], TYPES["computed_node"], TYPES["ui_global_transform"])
    for row in rows:
        components = row["components"]
        size = components[TYPES["computed_node"]]["size"]
        if components[TYPES["name"]] == name and min(size) > 0:
            return {"center": components[TYPES["ui_global_transform"]][-2:], "size": size}


def map_marker_position(game):
    rows = game.query(TYPES["computed_node"], TYPES["ui_global_transform"], VISIBILITY,
                      with_=(MAP_PLAYER_MARKER,))
    if len(rows) == 1:
        components = rows[0]["components"]
        if components[VISIBILITY] != "Hidden" and min(components[TYPES["computed_node"]]["size"]) > 0:
            return components[TYPES["ui_global_transform"]][-2:]


def map_view(game):
    rows = game.query(MAP_VIEW, with_=(MAP_OVERLAY,))
    assert_that(len(rows) <= 1, "地图同时存在多个根节点")
    return rows[0]["components"][MAP_VIEW] if rows else None


def relief_camera(game):
    rows = game.query(TYPES["camera"], with_=(MAP_RELIEF_CAMERA,))
    active = [row["entity"] for row in rows if row["components"][TYPES["camera"]]["is_active"]]
    assert_that(len(active) <= 1, "同时有多个街区地图相机渲染")
    return active[0] if active else None


def map_roads(game):
    rows = game.query(TYPES["name"])
    roads = [row["entity"] for row in rows if row["components"][TYPES["name"]] == MAP_ROADS_NAME]
    assert_that(len(roads) <= 1, "地图存在多个道路图层")
    return roads[0] if roads else None


def observe_map(game, evidence, name, *, expected, trigger):
    def read_state():
        return {"view": map_view(game), "marker": map_marker_position(game), "relief_camera": relief_camera(game)}

    capture_observation(game, evidence, name, expected=expected, read_state=read_state,
                        stable=lambda before, after: before == after, trigger=trigger)


def map_anchor(view, point):
    """将以画布中心为原点的归一化坐标转换为地图参考平面上的位置。"""
    x = point[0] * view["span"] * view["aspect"]
    z = point[1] * view["span"] / math.cos(view["tilt"])
    east, south = view["center"]
    sine, cosine = math.sin(view["yaw"]), math.cos(view["yaw"])
    return [east + cosine * x + sine * z, south - sine * x + cosine * z]


def check_map_navigation(game, character, canvas, camera, evidence):
    def wait_for_view(predicate, description):
        def matching():
            view = map_view(game)
            return view if view and predicate(view) else None

        return game.wait(matching, description)

    def zoom_to(name, span, anchor):
        game.move_cursor([origin + offset * length for origin, offset, length in zip(center, anchor, size)])
        before = map_view(game)
        lines = math.log(before["target_span"] / span, MAP_ZOOM_FACTOR_PER_LINE)
        step = evidence[name] = {"before": before, "wheel_lines": lines, "pointer_offset": anchor}
        game.call("world.write_message", {"message": MOUSE_WHEEL, "value": {
            "unit": "Line", "x": 0.0, "y": lines, "window": game.window, "phase": "Moved",
        }})
        lower, upper = sorted([before["span"], span])
        during = step["during"] = wait_for_view(
            lambda view: lower + MAP_VIEW_TOLERANCE_M < view["span"] < upper - MAP_VIEW_TOLERANCE_M
            and abs(view["target_span"] - span) < MAP_VIEW_TOLERANCE_M
            and abs(view["tilt"] - before["tilt"]) > ANGLE_TOLERANCE,
            "滚动后地图经过比例和俯角均已变化的中间画面",
        )
        assert_that(relief_camera(game) == camera, "地图缩放过程中更换了渲染相机")

        last_tilt = None
        stable_since = None

        def zoom_settled(view):
            nonlocal last_tilt, stable_since
            if view["span"] != view["target_span"]:
                return False
            now = monotonic()
            if last_tilt != view["tilt"]:
                last_tilt, stable_since = view["tilt"], now
            return now - stable_since >= 0.10

        after = step["after"] = wait_for_view(zoom_settled, "地图比例与俯角结束过渡")
        assert_that(relief_camera(game) == camera, "地图缩放完成时更换了渲染相机")
        shallow, steep = sorted([before["tilt"], after["tilt"]])
        assert_that(shallow + ANGLE_TOLERANCE < during["tilt"] < steep - ANGLE_TOLERANCE,
                    "缩放过程中俯角未经过起始角度和目标角度之间的画面")
        expected = map_anchor(before, anchor)
        for label, sample in (("缩放过程中", during), ("缩放完成后", after)):
            assert_that(math.dist(map_anchor(sample, anchor), expected) < MAP_VIEW_TOLERANCE_M,
                        f"{label}光标下的地图位置发生偏移")
        return after

    def drag(button, start, delta, predicate, description):
        game.move_cursor(start)
        with game.hold_button(button):
            game.move_cursor([a + b for a, b in zip(start, delta)])
            game.mouse_motion(delta)
            return wait_for_view(predicate, description)

    def recenter(before):
        game.tap("KeyR")
        x, _, z = position(game, character)
        after = wait_for_view(lambda view: math.dist(view["center"], [x, z]) < MAP_VIEW_TOLERANCE_M,
                              "R 将地图移到人物位置")
        assert_that(after["span"] == before["span"], "回到人物位置时地图比例改变")
        return after

    center, size = canvas["center"], canvas["size"]
    anchor = [0.10, -0.08]
    initial = map_view(game)
    panned = evidence["panned_overview"] = drag(
        "Left", center, [size[0] * 0.05, size[1] * 0.03],
        lambda view: all(a < b - MAP_VIEW_TOLERANCE_M for a, b in zip(view["center"], initial["center"])),
        "俯视时按住主键拖动地图",
    )
    evidence["recentered_overview"] = recenter(panned)

    transition = zoom_to("zoom_transition", MAP_TRANSITION_SPAN_M, anchor)
    near_tilt = math.radians(MAP_NEAR_TILT_DEG)
    assert_that(0.05 < transition["tilt"] < near_tilt - 0.10 and yaw_matches(transition["yaw"], initial["yaw"]),
                "缩放到街区尺度时没有保持北向并呈现过渡俯角")
    game.wait(lambda: map_marker_position(game), "过渡视角中人物标记可见")
    observe_map(game, evidence, "district-map-transition",
                expected="随视角倾斜，建筑立面开始显露，地面和道路保持平整，人物标记可见。",
                trigger={"span_m": MAP_TRANSITION_SPAN_M})

    detail = zoom_to("zoom_near", MAP_NEAR_SPAN_M, anchor)
    transform = game.get(camera, TYPES["transform"])[TYPES["transform"]]
    x, y, z, w = transform["rotation"]
    # 由相机局部 -Z 朝向的纵向分量求与竖直方向的夹角。
    cosine = min(1.0, max(-1.0, 2 * (y * z - w * x)))
    camera_tilt = math.acos(cosine)
    evidence["zoom_near"]["camera_tilt_degrees"] = math.degrees(camera_tilt)
    assert_that(abs(detail["tilt"] - near_tilt) < ANGLE_TOLERANCE
                and abs(camera_tilt - near_tilt) < ANGLE_TOLERANCE,
                f"近景状态和相机均应从竖直方向倾斜 {MAP_NEAR_TILT_DEG:.0f}°")
    rotated = evidence["rotated_near"] = drag(
        "Right", center, [size[0] * 0.14, 0.0],
        lambda view: not yaw_matches(view["yaw"], detail["yaw"]), "按住副键旋转倾斜地图",
    )
    assert_that(math.dist(detail["center"], rotated["center"]) < MAP_VIEW_TOLERANCE_M
                and detail["span"] == rotated["span"], "旋转地图时地图中心或比例改变")
    shifted = evidence["panned_near"] = drag(
        "Left", center, [size[0] * 0.05, 0.0],
        lambda view: math.dist(view["center"], rotated["center"]) > MAP_VIEW_TOLERANCE_M,
        "旋转后仍可按住主键拖动地图",
    )
    assert_that(yaw_matches(shifted["yaw"], rotated["yaw"]) and shifted["span"] == rotated["span"],
                "平移倾斜地图时角度或比例改变")
    evidence["recentered_near"] = recenter(shifted)

    def marker_centered():
        marker = map_marker_position(game)
        return marker if marker is not None and math.dist(marker, center) < 1.0 else None

    evidence["recentered_near_marker"] = game.wait(marker_centered, "近景居中后人物标记落在画布中心")
    observe_map(game, evidence, "district-map-near",
                expected="50° 近景可见不同高度和朝向的建筑屋顶与立面。地面平整，区域及道路颜色均匀，人物标记位于画布中心。",
                trigger={"span_m": MAP_NEAR_SPAN_M, "tilt_degrees": MAP_NEAR_TILT_DEG,
                         "drag_buttons": ["Right", "Left"], "key": "KeyR"})

    far = zoom_to("zoom_overview", initial["span"], anchor)
    assert_that(abs(far["tilt"]) < ANGLE_TOLERANCE
                and abs(far["span"] - initial["span"]) < MAP_VIEW_TOLERANCE_M,
                "缩远后未恢复初始比例和正俯视角")


def check_district_map(game, character, camera, sensitivity, pitch_sign, evidence):
    def cursor_options():
        return game.get(game.window, TYPES["cursor_options"])[TYPES["cursor_options"]]

    def cursor_released():
        options = evidence["open_cursor"] = cursor_options()
        return options["visible"] and options["grab_mode"] == "None"

    def cursor_recaptured():
        options = evidence["closed_cursor"] = cursor_options()
        capture = game.get(camera, TYPES["mouse_look_state"])[TYPES["mouse_look_state"]]
        return (not options["visible"] and options["grab_mode"] == "Locked"
                and capture["active"] and not capture["skip_motion"])

    before_view = evidence["before_view"] = camera_view(game, camera)
    game.tap("KeyM")
    initial_view = game.wait(lambda: map_view(game), "M 打开地图")
    assert_that(abs(initial_view["tilt"]) < ANGLE_TOLERANCE and yaw_matches(initial_view["yaw"], 0.0),
                "打开地图时没有使用北向正俯视角")
    visibility = "bevy_camera::visibility::Visibility"
    opening_layers = evidence["opening_layers"] = {
        row["components"][TYPES["name"]]: row["components"][visibility]
        for row in game.query(TYPES["name"], visibility)
        if row["components"][TYPES["name"]] in ("Map building footprint", "Map terrain and buildings")
    }
    assert_that(opening_layers == {"Map building footprint": "Hidden",
                                   "Map terrain and buildings": "Inherited"},
                f"打开地图时应直接显示完整底图，实际图层 {opening_layers}")
    game.wait(cursor_released, "地图打开时显示并释放光标", timeout=5)
    map_camera = evidence["map_camera"] = game.wait(lambda: relief_camera(game), "地图资产和离屏相机就绪")
    evidence["map_roads"] = game.wait(lambda: map_roads(game), "道路与建筑共用地图场景")
    canvas = evidence["canvas"] = game.wait(lambda: map_ui_geometry(game, "Map canvas"), "地图视口布局就绪")
    evidence["land_cover_legend"] = game.wait(lambda: map_ui_geometry(game, "Map land cover legend"),
                                             "公园、树林和水域图例已布局")
    resolution = game.get(game.window, TYPES["window"])[TYPES["window"]]["resolution"]
    expected_size = [resolution["physical_width"], resolution["physical_height"]]
    assert_that(math.dist(canvas["size"], expected_size) < 1.0, "地图画布没有填满窗口")
    actual_aspect = game.wait(lambda: map_view(game), "地图视角已同步")["aspect"]
    assert_that(math.isclose(actual_aspect, expected_size[0] / expected_size[1], abs_tol=0.001),
                "地图相机宽高比与画布不一致")
    start_marker = game.wait(lambda: map_marker_position(game), "人物标记布局就绪")
    start_body = position(game, character)
    evidence["before_move"] = {"body": start_body, "marker": start_marker}
    observe_map(game, evidence, "district-map-overview",
                expected="北向正俯视显示平面区域色块、道路、建筑轮廓和人物标记。",
                trigger={"key": "KeyM"})

    delta = [40.0, -30.0]
    pointer_target = [start_marker[0] + delta[0], start_marker[1] + delta[1]]
    game.move_cursor(start_marker)
    game.move_cursor(pointer_target)
    game.mouse_motion(delta)

    def marker_tracks_east():
        body, marker = position(game, character), map_marker_position(game)
        evidence["after_move"] = {"body": body, "marker": marker}
        return (marker is not None and body[0] > start_body[0] + MAP_TEST_WALK_M
                and marker[0] > start_marker[0] + 1.0 and abs(marker[1] - start_marker[1]) < 1.0)

    with game.hold_key("KeyD"):
        game.wait(marker_tracks_east, "人物及地图标记向东移动", timeout=10)
    # 人物已按输入前进多个模拟步，鼠标位移也已到达相机输入链。
    window = game.get(game.window, TYPES["window"])[TYPES["window"]]
    pointer_observed = window["internal"]["physical_cursor_position"]
    after_view = camera_sample(game, camera)
    evidence["map_pointer_motion"] = {"delta": delta, "target": pointer_target,
                                      "observed": pointer_observed, "camera": after_view}
    assert_that(pointer_observed == pointer_target, "自由光标未移动到目标位置")
    assert_that(reaches_angles(after_view, before_view["yaw"], before_view["pitch"]),
                "地图打开时鼠标位移改变了视角")
    wait_for_standing(game, character)
    check_map_navigation(game, character, canvas, map_camera, evidence)
    evidence["after_navigation_view"] = camera_sample(game, camera)
    assert_that(reaches_angles(evidence["after_navigation_view"], before_view["yaw"], before_view["pitch"]),
                "平移或旋转地图改变了第一人称视角")

    game.tap("KeyM")
    game.wait(lambda: map_view(game) is None, "再次按 M 关闭地图")
    game.wait(lambda: not game.query(with_=(MAP_RELIEF_CAMERA,)), "关闭后地图相机销毁")
    game.wait(lambda: map_roads(game) is None, "关闭后地图道路图层清理")
    game.wait(cursor_recaptured, "地图关闭后隐藏光标并恢复捕获", timeout=5)
    closed_view = evidence["closed_view"] = camera_sample(game, camera)
    assert_that(reaches_angles(closed_view, before_view["yaw"], before_view["pitch"]),
                "重新捕获时应用了地图打开期间的鼠标位移")
    evidence["resumed_look"] = aim(game, camera, (before_view["yaw"] - 0.15) % math.tau,
                                   before_view["pitch"] + 0.12, sensitivity, pitch_sign)


def check_ghost_flight(game, character, camera, ground, sensitivity, pitch_sign, evidence):
    def ghost_active():
        return any(row["entity"] == character for row in game.query(with_=(GHOST_MODE,)))

    def fly(key, label, check):
        def reached():
            sample = motion(game, character)
            evidence[label] = sample
            return check(sample)

        with game.hold_key(key, logical_key="Control" if key == "ControlLeft" else None):
            game.wait(reached, label, timeout=5)
        game.wait(lambda: math.hypot(*motion(game, character)["velocity"]) < 0.10,
                  f"松开 {key} 后飞行停止", timeout=5)

    prepare_edge_start(game, character, ground, evidence)
    boundary_z = evidence["fixture"]["edge"]["boundary_z"]
    start_y = position(game, character)[1]
    game.tap("AltLeft", logical_key="Alt")
    game.wait(ghost_active, "Alt 开启幽灵模式")
    fly("Space", "空格垂直上升", lambda sample: sample["position"][1] > start_y + 3.0)
    high_y = position(game, character)[1]
    fly("ControlLeft", "Ctrl 垂直下降", lambda sample: sample["position"][1] < high_y - 1.0)

    camera_forward = aim(game, camera, 0.0, -0.45, sensitivity, pitch_sign)["forward"]
    start = position(game, character)

    def follows_view(sample):
        velocity = sample["velocity"]
        speed = math.hypot(*velocity)
        alignment = sum(a * b for a, b in zip(velocity, camera_forward))
        return speed > 20.0 and alignment > speed * 0.99 and sample["position"][1] > start[1] + 0.8

    fly("KeyW", "W 沿抬头视线快速飞行", follows_view)
    aim(game, camera, math.pi, 0.0, sensitivity, pitch_sign)
    fly("KeyW", "穿过南侧空气墙", lambda sample: sample["position"][2] > boundary_z + 2.0)
    aim(game, camera, 0.0, 0.22, sensitivity, pitch_sign)
    evidence["screenshot"] = game.screenshot("ghost-beyond-boundary.png")
    # 沿同一路线飞回陆地，给退出后的落地留出空间。
    aim(game, camera, 0.0, 0.0, sensitivity, pitch_sign)
    fly("KeyW", "飞回空气墙内侧", lambda sample: sample["position"][2] < boundary_z - 3.0)
    game.tap("AltLeft", logical_key="Alt")
    game.wait(lambda: not ghost_active(), "Alt 恢复物理移动")
    wait_for_standing(game, character)
    evidence["landed"] = motion(game, character)


def exercise(game):
    with game.case("PHYS-02.relative_yaw_pitch") as evidence:
        original_scene = start_session(game)
        character, camera = original_scene["character"][0], original_scene["camera"][0]
        wait_for_standing(game, character)
        original_position = position(game, character)
        original_items = sorted(position(game, item) for item in original_scene["items"])
        camera_settings = game.resource(TYPES["game_settings"])["camera"]
        sensitivity = camera_settings["mouse_sensitivity"]
        pitch_sign = -1 if camera_settings["invert_y"] else 1
        evidence["camera_settings"] = camera_settings
        check_relative_look(game, character, camera, sensitivity, pitch_sign, evidence)

    with game.case("PHYS-02.pitch_limits") as evidence:
        check_pitch_limits(game, camera, sensitivity, pitch_sign, evidence)

    with game.case("VIEW-01.wasd") as evidence:
        facing = aim(game, camera, 0.6, 0.25, sensitivity, pitch_sign)
        check_wasd(game, character, camera, facing, evidence)

    with game.case("VIEW-05.edge_wall_and_restart") as evidence:
        total_tiles = len(json.loads((ROOT / "assets/maps/shinjuku/buildings.json").read_text(encoding="utf-8"))["tiles"])
        original_tiles = streamed_buildings(game)
        evidence["streamed_tiles"] = {"index_total": total_tiles, "near_spawn": original_tiles}
        assert_that(0 < len(original_tiles) < total_tiles, "出生点没有按需装配建筑瓦片")
        aim(game, camera, 0.0, 0.0, sensitivity, pitch_sign)
        check_edge_wall(game, character, original_scene["ground"][0], evidence)
        game.wait(lambda: not set(original_tiles).intersection(streamed_buildings(game)), "远离出生点后卸载原有瓦片")
        evidence["streamed_tiles"]["near_edge"] = streamed_buildings(game)
        wait_for_standing(game, character)
        edge_view = aim(game, camera, math.pi / 2, 0.30, sensitivity, pitch_sign)["view"]
        observe_view(game, character, camera, evidence, "edge-wall",
                     expected="沿街区边缘看见地形与外部，边界处没有墙面遮挡。",
                     view=edge_view, trigger={"movement": "KeyS"})
        game.tap("Escape")
        game.wait(lambda: state(game, "Paused"), "碰到边界后仍可暂停")
        game.click("ReturnToMenu")
        game.wait(lambda: state(game, "MainMenu"), "回到主菜单")
        assert_that(not any(session_entities(game).values()), "离开后仍存在旧场景实体")
        assert_that(not streamed_buildings(game), "离开后仍存在旧建筑瓦片实体")
        new_scene = start_session(game)
        new_character, new_camera = new_scene["character"][0], new_scene["camera"][0]
        wait_for_standing(game, new_character)
        recreated = motion(game, new_character)
        new_view = camera_view(game, new_camera)
        new_items = sorted(position(game, item) for item in new_scene["items"])
        evidence["streamed_tiles"]["after_restart"] = streamed_buildings(game)
        evidence.update(original_scene=original_scene, new_scene=new_scene, original_position=original_position,
                        position=recreated["position"],
                        original_items=original_items, new_items=new_items, camera=new_view)
        assert_that(all(set(new_scene[kind]).isdisjoint(ids) for kind, ids in original_scene.items()),
                    "重开场景沿用了旧实体")
        assert_that(math.dist(recreated["position"], original_position) < 0.15
                    and all(math.dist(before, after) < 0.15 for before, after in zip(original_items, new_items))
                    and abs(new_view["pitch"]) < 0.001
                    and abs(math.remainder(new_view["yaw"], math.tau)) < 0.001,
                    "重开场景没有恢复角色出生位置、方块布局和初始镜头")
        observe_view(game, new_character, new_camera, evidence, "edge-restarted",
                     expected="重回默认出生视角，城市场景和灰盒箱体恢复，暂停覆盖层消失。",
                     view=new_view,
                     trigger={"actions": ["ReturnToMenu", "StartGame"]})

    with game.case("VIEW-06.district_map") as evidence:
        check_district_map(game, new_character, new_camera, sensitivity, pitch_sign, evidence)

    with game.case("VIEW-07.ghost_flight") as evidence:
        check_ghost_flight(game, new_character, new_camera, new_scene["ground"][0],
                           sensitivity, pitch_sign, evidence)


if __name__ == "__main__":
    raise SystemExit(run("view", CASES, exercise))
