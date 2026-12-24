"""检查工作区自包含性与本机依赖许可。

@author Andersen
"""
from pathlib import Path

import licenses
from project import host, metadata, options, read, run
from release import ROOT, project_version


def check():
    """源码归档无需 Git。检出目录另行核对暂存文件及敏感路径。"""
    if (ROOT / '.git').exists():
        run('git', 'diff', '--check')
        run('git', 'diff', '--cached', '--check')
        for name in read('git', 'ls-files', '-z').split('\0'):
            if (name.startswith(('docs/private/', 'target/', '.env.')) or name == '.env'
                    or name.endswith(('.p12', '.pem', '.key', '.sqlite', '.pfx', '.eml'))):
                raise ValueError(f'不应跟踪的路径 {name}')
    for package in metadata()['packages']:
        for dep in package['dependencies']:
            if dep.get('path') and not Path(dep['path']).resolve().is_relative_to(ROOT):
                raise ValueError(f"外部路径依赖 {dep['name']}")
    licenses.verify()
    licenses.verify_tree(host()[0])
    print('Owl', project_version(), '依赖和许可检查通过', flush=True)


if __name__ == '__main__':
    options(__doc__, 'all')
    check()
