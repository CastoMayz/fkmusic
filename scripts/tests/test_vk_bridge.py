import subprocess
import tempfile
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import vk_bridge


class VkApiException(Exception):
    def __init__(self, **details):
        self.details = details


class DiagnosticTest(unittest.TestCase):
    def test_check_uses_disabled_logger_and_requires_client(self):
        with tempfile.TemporaryDirectory() as cwd:
            package = Path(cwd, "vkpymusic")
            package.mkdir()
            (package / "__init__.py").write_text(
                "import sys\nassert 'vkpymusic.utils.logger' in sys.modules\nService = vk_api = object()")
            cmd = [sys.executable, "-S", "-c", Path(vk_bridge.__file__).read_text(), "--check"]
            missing = subprocess.run(cmd, cwd=cwd, capture_output=True)
            self.assertNotEqual(missing.returncode, 0)
            (package / "client.py").write_text("VkMobileClient = object()")
            result = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, check=True)
            self.assertEqual(result.stdout.strip(), sys.version.split()[0])


class AuthTest(unittest.TestCase):
    def exercise(self, responses, answers):
        calls, pending = [], iter(responses)

        def make_request(request):
            calls.append(request)
            result = next(pending)
            if isinstance(result, Exception):
                raise result
            return SimpleNamespace(data=result)

        client = SimpleNamespace(user_agent="fixture-agent")
        api = SimpleNamespace(
            VkApiException=VkApiException,
            make_request=make_request,
            VkApiRequestBuilder=SimpleNamespace(
                build_req_auth=lambda **args: ("login", args["code"]),
                build_req_2fa_code=lambda **args: ("call", args["sid"]),
            ),
        )
        with (
            patch.object(vk_bridge, "send") as send,
            patch.object(vk_bridge, "receive", side_effect=[{"answer": answer} for answer in answers]),
        ):
            vk_bridge.authenticate({"login": "test-user", "password": "test-password"}, api, client)
        return calls, [(call.args[0], call.kwargs) for call in send.call_args_list]

    def test_sms_without_optional_fields_reprompts_on_rejected_code(self):
        calls, events = self.exercise([
            VkApiException(error="need_validation", validation_type="2fa_sms"),
            VkApiException(error="invalid_request"), {"access_token": "fixture-token"},
        ], ["111111", "222222"])
        self.assertEqual(calls, [("login", None), ("login", "111111"), ("login", "222222")])
        self.assertEqual([name for name, _ in events], ["challenge", "challenge", "session"])
        self.assertIn("SMS", events[0][1]["prompt"])
        self.assertIn("отклонил код", events[1][1]["prompt"])

    def test_authenticator_prompts_without_phone_call(self):
        calls, events = self.exercise([
            VkApiException(error="need_validation", validation_type="2fa_app", validation_sid="unused"),
            {"access_token": "fixture-token"},
        ], ["123456"])
        self.assertEqual(calls, [("login", None), ("login", "123456")])
        self.assertIn("приложения", events[0][1]["prompt"])

    def test_call_requires_phone_validation(self):
        calls, events = self.exercise([
            VkApiException(error="need_validation", validation_type="2fa_callreset", validation_sid="sid"),
            {}, {"access_token": "fixture-token"},
        ], ["2233"])
        self.assertEqual(calls, [("login", None), ("call", "sid"), ("login", "2233")])
        self.assertEqual([name for name, _ in events], ["challenge", "session"])

    def test_flood_control_stops_before_prompting(self):
        calls, events = self.exercise([VkApiException(error="9;Flood control")], [])
        self.assertEqual(calls, [("login", None)])
        self.assertEqual(events[0][0], "error")
        self.assertIn("ограничил", events[0][1]["message"])

    def test_code_retry_limit(self):
        calls, events = self.exercise([
            VkApiException(error="need_validation", validation_type="sms"),
            *[VkApiException(error="invalid_request") for _ in range(3)],
        ], ["111111", "222222", "333333"])
        self.assertEqual(len(calls), 4)
        self.assertEqual([name for name, _ in events], ["challenge", "challenge", "challenge", "error"])
