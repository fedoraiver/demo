"""以实际游戏输入验证灰盒场景、单次起跳和静态障碍。"""

import math
import time

from driver import TYPES, assert_that, run
from gameplay import camera_view, motion, position, start_session


CASES = {
    "PHYS-01.initial_scene": "一块地面、一名接地角色、三个方块和一个第一人称相机，初始眼位高于脚底 1.65 m。",
    "PHYS-04.single_jump": "长按空格，从地面起跳一次，随后落地并保持接地。",
    "PHYS-05.static_cube_interaction": "靠近方块时按 E，方块保持静止，且不建立持有。",
    "PHYS-03.static_obstacle": "持续按 W 使角色接近方块并受阻，方块保持原位。",
}


def exercise(game):
    with game.case("PHYS-01.initial_scene") as evidence:
        scene = start_session(game)
        character, camera = scene["character"][0], scene["camera"][0]

        def on_ground():
            current = motion(game, character)
            return current if current["grounded"] and abs(current["velocity"][1]) < 0.08 else None

        standing = game.wait(on_ground, "初始角色接地")
        evidence.update(scene=scene, standing=standing)
        transforms = [game.get(entity, TYPES["transform"])[TYPES["transform"]]
                      for entity in (character, camera)]
        eye_height = transforms[1]["translation"][1] - transforms[0]["translation"][1]
        view = camera_view(game, camera)
        evidence.update(eye_height=eye_height, yaw=view["yaw"], pitch=view["pitch"])
        assert_that(math.isclose(eye_height, 1.65, abs_tol=0.02)
                    and math.isclose(view["eye_height"], 1.65, abs_tol=0.0001),
                    f"相机眼位高度为 {eye_height:.3f} m")
        assert_that(abs(view["yaw"]) < 0.001 and abs(view["pitch"]) < 0.001,
                    f"初始相机角度为 {view}")
        evidence["screenshot"] = game.screenshot("game.png")

    with game.case("PHYS-04.single_jump") as evidence:
        def rising():
            current = motion(game, character)
            return current if (not current["grounded"] and current["velocity"][1] > 0.5
                               and current["position"][1] > standing["position"][1] + 0.08) else None

        game.key_down("Space")
        try:
            evidence["rise"] = game.wait(rising, "观察起跳和向上速度")
            landing = game.wait(on_ground, "保持空格按下并落地")
            evidence["landing"] = landing
            held_until = time.monotonic() + 0.28
            while time.monotonic() < held_until:
                after = motion(game, character)
                evidence["after_landing"] = after
                assert_that(after["grounded"] and after["velocity"][1] < 0.5
                            and abs(after["position"][1] - landing["position"][1]) < 0.04,
                            "持续按住空格时落地后再次离开地面")
        finally:
            game.key_up("Space")

    with game.case("PHYS-05.static_cube_interaction") as evidence:
        before = {cube: position(game, cube) for cube in scene["items"]}
        log_start = game.log_path.stat().st_size
        game.tap("KeyE")

        def pickup_refused():
            # 等待交互系统消费 E，避免在固定步处理按键前读到不变的方块。
            with game.log_path.open("rb") as log:
                log.seek(log_start)
                for line in log:
                    if b"demo::gameplay: No pickable item in range " in line:
                        return line.decode("utf-8", errors="replace").strip()
                return None

        evidence["interaction_log"] = game.wait(pickup_refused, "E 已处理且没有可拾取目标")
        after = {cube: position(game, cube) for cube in scene["items"]}
        held = game.query(TYPES["held_target"], with_=(TYPES["item"],), strict=False)
        evidence.update(before=before, after=after, held=held)
        assert_that(after == before and not held, "交互改变了静态方块或建立了持有状态")

    with game.case("PHYS-03.static_obstacle") as evidence:
        start = motion(game, character)
        nearest = min(before, key=lambda cube: math.dist(start["position"], before[cube]))

        def blocked_by_cube():
            current = motion(game, character)
            forward_distance = start["position"][2] - current["position"][2]
            gap = current["position"][2] - before[nearest][2]
            horizontal_speed = math.hypot(current["velocity"][0], current["velocity"][2])
            if (current["grounded"] and forward_distance > 0.20
                    and 0.30 < gap < 0.80 and horizontal_speed < 0.12):
                return current
            return None

        with game.hold_key("KeyW"):
            stopped = game.wait(blocked_by_cube, "角色向前接近并被最近方块阻挡")
        after = {cube: position(game, cube) for cube in scene["items"]}
        evidence.update(obstacle=nearest, start=start, stopped=stopped,
                        before=before, after=after)
        assert_that(after == before, "角色撞击后静态方块发生位移")


if __name__ == "__main__":
    raise SystemExit(run("physics", CASES, exercise))
