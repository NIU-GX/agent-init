"""一次性运行机上的真实套件验收。只记录固定阶段与组件名。"""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from installed import app_data, stop_app
from codex_desktop import verify_window


def run():
    if os.environ.get('RUNNER_ENVIRONMENT') != 'github-hosted':
        raise RuntimeError('需要 GitHub 托管的一次性运行机')
    key = os.environ.pop('TOKEN_MATRIX_E2E_KEY', '').strip()
    if not key or os.environ.get('DESKTOP_TEST_CA'):
        raise RuntimeError('需要线上测试 Key 和系统 HTTPS 信任链')
    root = app_data() / 'setup'
    if any(root.glob('suite-*.json')):
        raise RuntimeError('需要全新的套件安装记录')
    expected_hash = hashlib.sha256(key.encode()).hexdigest()
    preflight = Path(__file__).with_name('suite-preflight.mjs')
    channels = subprocess.check_output(['node', str(preflight)], text=True,
                                       env=dict(os.environ, TOKEN_MATRIX_E2E_KEY=key)).strip().split(',')
    with tempfile.TemporaryDirectory() as tmp:
        result = Path(tmp) / 'result.json'
        env = dict(os.environ, DESKTOP_AGENT='suite', DESKTOP_RESULT=str(result))
        app = subprocess.Popen([os.environ['DESKTOP_EXECUTABLE']], cwd=tempfile.gettempdir(), env=env,
                               stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            app.stdin.write(key.encode())
            app.stdin.close()
            deadline = time.monotonic() + 65 * 60
            while not result.exists():
                if app.poll() is not None or time.monotonic() >= deadline:
                    raise RuntimeError('套件验收进程退出或超时')
                receipt = root / 'suite-ccswitch.json'
                if receipt.is_file():
                    program = json.loads(receipt.read_text(encoding='utf-8'))['entry']['program']
                    confirm_import(program)
                time.sleep(1)
            ui = json.loads(result.read_text(encoding='utf-8'))
            if not ui['ready']:
                raise RuntimeError('套件验收失败：' + ui['stage'])
            agents = set(ui['agents'])
            supported = {'codex', 'claude', 'agy'}
            if not agents or not agents <= supported or agents != set(channels):
                raise RuntimeError('没有可验证的授权 Agent')
            if os.environ.get('REQUIRE_ALL') == 'true' and agents != supported:
                raise RuntimeError('发布验收需要覆盖全部三个 Agent')
            for component in ('ccswitch', 'orca', *sorted(agents)):
                receipt = json.loads((root / f'suite-{component}.json').read_text(encoding='utf-8'))
                program = Path(receipt['entry']['program']).resolve(strict=True)
                if component in agents and (not receipt['submitted'] or receipt['verifiedKey'] != expected_hash):
                    raise RuntimeError('缺少本次 Key 的已验证回执：' + component)
                if component == 'orca':
                    if sys.platform.startswith('linux'):
                        subprocess.run(['xdotool', 'search', '--sync', '--onlyvisible', '--class', 'orca'],
                                       check=True, timeout=45, stdout=subprocess.DEVNULL)
                    else:
                        verify_window(program)
            print('已验证 CC Switch、Orca 及授权 Agent：' + ', '.join(sorted(agents)))
        finally:
            stop_app(app)


def confirm_import(program):
    """只操作 CC Switch 供应商导入对话框内的确认按钮。"""
    titles = ('Confirm Import Provider', '确认导入供应商配置')
    labels = ('Import', '导入')
    if sys.platform == 'win32':
        from pywinauto import Desktop
        for window in Desktop(backend='uia').windows(title_re=r'(?i).*CC Switch.*', visible_only=True):
            controls = window.descendants()
            buttons = [item for item in controls if item.element_info.control_type == 'Button' and item.window_text() in labels]
            if buttons and any(item.window_text() in titles for item in controls):
                buttons[-1].invoke()
    elif sys.platform == 'darwin':
        # macOS WebView 的可访问性树使用 AXButton 和 AXHeading。
        from ApplicationServices import (AXUIElementCreateApplication, AXUIElementCopyAttributeValue,
                                         AXUIElementPerformAction)
        from AppKit import NSWorkspace
        def attr(el, name):
            status, value = AXUIElementCopyAttributeValue(el, name, None)
            return value if status == 0 else None
        for app in NSWorkspace.sharedWorkspace().runningApplications():
            url = app.executableURL()
            if not url or Path(url.path()).resolve() != Path(program).resolve():
                continue
            nodes = list(attr(AXUIElementCreateApplication(app.processIdentifier()), 'AXWindows') or [])
            title = False
            button = None
            while nodes:
                el = nodes.pop()
                values = [attr(el, name) for name in ('AXTitle', 'AXDescription', 'AXValue')]
                title |= any(text in values for text in titles)
                if attr(el, 'AXRole') == 'AXButton' and any(text in values for text in labels):
                    button = el
                nodes.extend(attr(el, 'AXChildren') or [])
            if title and button:
                AXUIElementPerformAction(button, 'AXPress')
    else:
        import pyatspi
        for app in pyatspi.Registry.getDesktop(0):
            if 'ccswitch' not in (app.name or '').lower().replace(' ', '').replace('-', ''):
                continue
            if not pyatspi.findDescendant(app, lambda el: el.name in titles):
                continue
            button = pyatspi.findDescendant(app, lambda el: el.name in labels and el.getRoleName() == 'push button')
            if button:
                button.queryAction().doAction(0)


if __name__ == '__main__':
    run()
