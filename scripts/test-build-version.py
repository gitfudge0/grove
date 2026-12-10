#!/usr/bin/env python3
"""Verify Grove's build-script fingerprinting with real incremental Cargo builds."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class BuildVersionTest(unittest.TestCase):
    def test_incremental_build_identity(self):
        with tempfile.TemporaryDirectory() as scratch:
            repo = Path(scratch) / 'repo'
            repo.mkdir()
            env = dict(os.environ, CARGO_TARGET_DIR=str(Path(scratch) / 'target'))
            # Keep the invoking repository's toolchain when testing outside its checkout.
            toolchain = (Path(__file__).resolve().parents[1] / 'rust-toolchain.toml')
            shutil.copyfile(toolchain, repo / toolchain.name)

            def run(*args):
                return subprocess.check_output(args, cwd=repo, env=env, text=True).strip()

            def commit(message):
                run('git', '-c', 'user.name=Fixture', '-c', 'user.email=test@example.org',
                    '-c', 'commit.gpgsign=false', 'commit', '--allow-empty', '-qm', message)
                return run('git', 'rev-parse', 'HEAD')[:12]

            def check_version(expected):
                self.assertEqual(run('cargo', 'run', '--offline', '--locked', '--quiet'), expected)

            run('git', 'init', '-q')
            manifest = repo / 'Cargo.toml'
            manifest.write_text('[package]\nname="version-fixture"\nversion="1.2.4-dev"\nedition="2024"\n')
            (repo / 'src').mkdir()
            (repo / 'src/main.rs').write_text('fn main() { println!("{}", env!("GROVE_BUILD_VERSION")); }')
            helper = Path(__file__).resolve().parents[1] / 'build_support/version.rs'
            shutil.copyfile(helper, repo / 'version.rs')
            (repo / 'build.rs').write_text('mod version; fn main() { version::emit(); }')
            tracked = repo / 'notes.txt'
            tracked.write_text('original')
            run('cargo', 'generate-lockfile', '--offline')
            run('git', 'add', '.')
            first = commit('First checkpoint')
            check_version(f'1.2.4-dev.g{first}')
            second = commit('Advance HEAD without changing the source')
            expected = f'1.2.4-dev.g{second}'
            check_version(expected)
            tracked.write_text('edited')
            check_version(expected + ' (dirty)')
            run('git', 'restore', 'notes.txt')
            check_version(expected)
            manifest.write_text(manifest.read_text().replace('1.2.4-dev', '1.2.4'))
            run('cargo', 'generate-lockfile', '--offline')
            check_version('1.2.4')


if __name__ == '__main__':
    unittest.main()
