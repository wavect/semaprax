import copy
import threading
import unittest

from tasks import Tasks, Problem


def body(message_id="m1", immediate=False):
    request = {
        "message": {
            "messageId": message_id,
            "role": "ROLE_USER",
            "parts": [{"text": "Compute 6 times 7"}],
            "metadata": {"maxTokens": 32, "allowRun": True},
        }
    }
    if immediate:
        request["configuration"] = {"returnImmediately": True}
    return request


class TaskTests(unittest.TestCase):
    def make_tasks(self, execute=None, **options):
        if execute is None:
            execute = lambda *args: {"outcome": "success", "taskId":args[1]}
        tasks = Tasks(execute, **options)
        self.addCleanup(tasks.close)
        return tasks

    def problem(self, status, call):
        with self.assertRaises(Problem) as caught:
            call()
        self.assertEqual(caught.exception.status, status)

    def test_completion_and_tenant_isolation(self):
        tasks = self.make_tasks()
        task = tasks.send("a", body())
        self.assertEqual(task["status"]["state"], "TASK_STATE_COMPLETED")
        self.assertEqual(task["artifacts"][0]["parts"][0]["data"]["outcome"], "success")
        self.assertEqual(tasks.get("a", task["id"]), task)
        self.problem(404, lambda: tasks.get("b", task["id"]))
        self.problem(404, lambda: tasks.cancel("b", task["id"]))
        self.problem(409, lambda: tasks.send("a", body()))
        other = tasks.send("b", body())
        self.assertNotEqual(other["id"], task["id"])

    def test_reject_invalid_authority_and_shape(self):
        tasks = self.make_tasks()
        cases = []
        for key, value in (("allowRun", False), ("allowRun", 1),
                           ("maxTokens", True), ("maxTokens", 0),
                           ("maxTokens", 65), ("maxTokens", 1.5),
                           ("filesystem", True)):
            request = body()
            request["message"]["metadata"][key] = value
            cases.append(request)
        for key, value in (("role", "ROLE_AGENT"), ("parts", []),
                           ("parts", [{"text": "x", "url": "file:///x"}]),
                           ("messageId", "")):
            request = body()
            request["message"][key] = value
            cases.append(request)
        request = body()
        request["configuration"] = {"returnImmediately": True, "historyLength": 9}
        cases.append(request)
        request = body()
        request["authority"] = "admin"
        cases.append(request)
        for request in cases:
            with self.subTest(request=request):
                with self.assertRaises(Problem):
                    tasks.send("a", copy.deepcopy(request))

    def test_quota_is_not_refunded(self):
        tasks = self.make_tasks(quota=32)
        tasks.send("a", body())
        self.problem(429, lambda: tasks.send("a", body("m2")))
        tasks.send("b", body())

    def test_cancel_prevents_late_publication(self):
        started = threading.Event()
        stopped = threading.Event()

        def execute(tenant, task_id, prompt, max_tokens, cancel):
            started.set()
            cancel.wait(5)
            stopped.set()
            return {"outcome": "success", "taskId":task_id}

        tasks = self.make_tasks(execute)
        task = tasks.send("a", body(immediate=True))
        self.assertTrue(started.wait(5))
        canceled = tasks.cancel("a", task["id"])
        self.assertEqual(canceled["status"]["state"], "TASK_STATE_CANCELED")
        self.assertTrue(stopped.wait(5))
        tasks.close()
        final = tasks.get("a", task["id"])
        self.assertEqual(final["status"]["state"], "TASK_STATE_CANCELED")
        self.assertFalse(final.get("artifacts"))

    def test_cancel_queued_never_dispatches_or_refunds(self):
        started = threading.Event()
        calls = []

        def execute(tenant, task_id, prompt, max_tokens, cancel):
            calls.append(task_id)
            started.set()
            cancel.wait(5)
            return {"outcome": "success", "taskId": task_id}

        tasks = self.make_tasks(execute, quota=64)
        active = tasks.send("a", body(immediate=True))
        self.assertTrue(started.wait(5))
        waiting = tasks.send("a", body("queued", immediate=True))
        ended = tasks.cancel("a", waiting["id"])
        self.assertEqual(ended["status"]["state"], "TASK_STATE_CANCELED")
        self.problem(409, lambda: tasks.cancel("a", waiting["id"]))
        self.problem(429, lambda: tasks.send("a", body("again", immediate=True)))
        tasks.close()
        self.assertEqual(calls, [active["id"]])

    def test_task_capacity_does_not_crowd_out_another_tenant(self):
        tasks = self.make_tasks()
        for i in range(4):
            tasks.send("a", body(str(i)))
        self.problem(429, lambda: tasks.send("a", body("full")))
        self.assertEqual(tasks.send("b", body())["status"]["state"], "TASK_STATE_COMPLETED")

    def test_executor_failure(self):
        def execute(*args):
            raise RuntimeError("failure")

        tasks = self.make_tasks(execute)
        task = tasks.send("a", body())
        self.assertEqual(task["status"]["state"], "TASK_STATE_FAILED")
        self.assertFalse(task.get("artifacts"))


if __name__ == "__main__":
    unittest.main()
