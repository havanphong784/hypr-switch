import importlib.machinery
import importlib.util
import unittest

loader = importlib.machinery.SourceFileLoader("hypr_switch", "hypr-switch")
spec = importlib.util.spec_from_loader(loader.name, loader)
mod = importlib.util.module_from_spec(spec)
loader.exec_module(mod)

class PlanTests(unittest.TestCase):
    def test_compact_sorted_numeric_ids(self):
        ws = [{"id": 8}, {"id": 1}, {"id": 4}]
        self.assertEqual(mod.compact_plan(ws), [(4, 2), (8, 3)])
    def test_already_compact(self):
        self.assertEqual(mod.compact_plan([{"id": 1}, {"id": 2}]), [])

if __name__ == "__main__": unittest.main()

class OverlayEnvironmentTests(unittest.TestCase):
    def test_overlay_env_resolves_wayland_socket_from_runtime_dir(self):
        from unittest.mock import patch
        with patch.dict(mod.os.environ, {"XDG_RUNTIME_DIR": "/run/user/1000"}, clear=True), \
             patch.object(mod.Path, "glob", return_value=[mod.Path("/run/user/1000/wayland-1")]):
            env = mod.overlay_environment()
        self.assertEqual(env["WAYLAND_DISPLAY"], "wayland-1")

    def test_overlay_env_preserves_existing_wayland_socket(self):
        from unittest.mock import patch
        with patch.dict(mod.os.environ, {"XDG_RUNTIME_DIR": "/run/user/1000", "WAYLAND_DISPLAY": "wayland-2"}, clear=True):
            env = mod.overlay_environment()
        self.assertEqual(env["WAYLAND_DISPLAY"], "wayland-2")


class DispatcherTests(unittest.TestCase):
    def test_focus_uses_lua_dispatch_expression(self):
        from unittest.mock import patch
        with patch.object(mod, "hypr") as call:
            mod.switch("next")
        call.assert_called_once_with("dispatch", 'hl.dsp.focus({ workspace = "e+1" })')

    def test_workspace_id_change_uses_lua_dispatch_expression(self):
        from unittest.mock import patch
        with patch.object(mod, "hypr") as call:
            expression = (
                "hl.dsp.workspace.change_id({ workspace = \"5\", id = 4 })"
            )
            mod.hypr("dispatch", expression)
        call.assert_called_once_with("dispatch", expression)

    def test_focus_window_dispatches_by_address(self):
        from unittest.mock import patch
        with patch.object(mod, "hypr") as call:
            mod.focus_window("0x123abc")
        call.assert_called_once_with(
            "dispatch", 'hl.dsp.focus({ window = "address:0x123abc" })'
        )

    def test_valid_session_requires_live_window_selection(self):
        state = {
            "monitor": "eDP-1",
            "order": [6, 2],
            "index": 1,
            "windows": ["0x1", "0x2"],
            "window_index": 0,
        }
        self.assertTrue(mod.valid_session(state, [{"id": 6, "monitor": "eDP-1"}, {"id": 2, "monitor": "eDP-1"}], "eDP-1"))
        state["window_index"] = 2
        self.assertFalse(mod.valid_session(state, [{"id": 6, "monitor": "eDP-1"}, {"id": 2, "monitor": "eDP-1"}], "eDP-1"))

    def test_advance_window_wraps(self):
        state = {"windows": ["0x1", "0x2"], "window_index": 1}
        self.assertEqual(mod.advance_window(state)["window_index"], 0)

    def test_selected_window_workspace_tracks_selected_client(self):
        state = {"windows": ["0x1", "0x2"], "window_index": 1}
        clients = [
            {"address": "0x1", "workspace": {"id": 2}},
            {"address": "0x2", "workspace": {"id": 7}},
        ]
        self.assertEqual(mod.selected_window_workspace(state, clients), 7)

class WindowGridTests(unittest.TestCase):
    def test_reverse_and_vertical_motion(self):
        state = {"windows": list(range(7)), "window_index": 0}
        self.assertEqual(mod.advance_window(state, -1)["window_index"], 6)
        self.assertEqual(mod.advance_window(state, -3)["window_index"], 3)
        self.assertEqual(mod.advance_window(state, 3)["window_index"], 6)

    def test_single_workspace_is_enough(self):
        state = dict(monitor="A", order=[1], index=0, windows=["0x1", "0x2"], window_index=1)
        self.assertTrue(mod.valid_session(state, [dict(id=1, monitor="A")], "A"))

    def test_focus_order_across_workspaces(self):
        from unittest.mock import patch
        clients = [dict(address=addr, workspace=dict(id=ws), focusHistoryID=rank)
                   for addr, ws, rank in [("0xa", 1, 0), ("0xb", 1, 3), ("0xc", 2, 1),
                                          ("0xd", 3, 2), ("0xe", 1, -1)]]
        with patch.object(mod, "hypr", side_effect=[clients[0], clients]):
            self.assertEqual(mod.window_order("A", [1, 2]), ["0xa", "0xc", "0xb", "0xe"])


class PickerSessionTests(unittest.TestCase):
    def test_old_overlay_cannot_cancel_or_commit_new_session(self):
        from tempfile import TemporaryDirectory
        from unittest.mock import patch
        with TemporaryDirectory() as cache, patch.dict(mod.os.environ, {"XDG_CACHE_HOME": cache}), \
                patch.object(mod, "hypr") as hypr:
            state = {"token": "current", "order": [1]}
            mod.write_json_atomic(mod.session_path(), state)
            mod.cancel_workspace("old")
            mod.commit_workspace("0x1", "old")
            hypr.assert_not_called()
            self.assertEqual(mod.read_json(mod.session_path(), None), state)
            mod.cancel_workspace("current")
            self.assertFalse(mod.session_path().exists())

    def test_metadata_is_keyed_by_window_not_application(self):
        from unittest.mock import patch
        info = {}
        clients = [{"address": addr, "class": "Editor", "title": title, "workspace": {"id": 2}}
                   for addr, title in [("0x1", "One"), ("0x2", "Two")]]
        with patch.object(mod, "hypr", side_effect=[clients[1], clients]):
            self.assertEqual(mod.window_order("A", [2], info), ["0x2", "0x1"])
        self.assertEqual(info["0x2"], {"app": "Editor", "title": "Two", "workspace": 2})
