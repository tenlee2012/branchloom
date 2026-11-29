import { existsSync, mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'

import {
  isDesktopBuildArgs,
  normalizeDesktopBundleFilenames,
  resolveDesktopBundleRoot,
} from './desktop-bundle-names.mjs'

const fixtures = []

function createBundleWorkspace({ productName = '有谱', targetTriple = 'x86_64-pc-windows-msvc', profile = 'release' } = {}) {
  const workspace = mkdtempSync(path.join(tmpdir(), 'branchloom-bundles-'))
  fixtures.push(workspace)
  mkdirSync(path.join(workspace, 'packages/desktop/src-tauri'), { recursive: true })
  writeFileSync(
    path.join(workspace, 'packages/desktop/src-tauri/tauri.conf.json'),
    JSON.stringify({ productName }),
  )
  const bundleRoot = path.join(workspace, 'target', ...(targetTriple ? [targetTriple] : []), profile, 'bundle')
  mkdirSync(path.join(bundleRoot, 'nsis'), { recursive: true })
  mkdirSync(path.join(bundleRoot, 'dmg'), { recursive: true })
  mkdirSync(path.join(bundleRoot, 'deb'), { recursive: true })
  mkdirSync(path.join(bundleRoot, 'appimage'), { recursive: true })
  mkdirSync(path.join(bundleRoot, `macos/${productName}.app`), { recursive: true })
  return { workspace, bundleRoot }
}

afterEach(() => {
  for (const directory of fixtures.splice(0)) {
    rmSync(directory, { recursive: true, force: true })
  }
})

describe('desktop bundle ASCII filename normalization', () => {
  it('recognizes desktop build commands and skips non-desktop or no-bundle commands', () => {
    expect(isDesktopBuildArgs(['build', '--bundles', 'nsis'])).toBe(true)
    expect(isDesktopBuildArgs(['-v', 'build', '--target', 'x86_64-pc-windows-msvc'])).toBe(true)
    expect(isDesktopBuildArgs(['android', 'build', '--apk'])).toBe(false)
    expect(isDesktopBuildArgs(['icon', 'src-tauri/app-icon-manifest.json'])).toBe(false)
    expect(isDesktopBuildArgs(['dev'])).toBe(false)
    expect(isDesktopBuildArgs(['build', '--no-bundle'])).toBe(false)
    expect(isDesktopBuildArgs(['build', '--help'])).toBe(false)
  })

  it('resolves bundle root respecting target triple, debug/profile, and CARGO_TARGET_DIR', () => {
    expect(resolveDesktopBundleRoot(['build', '--target', 'x86_64-pc-windows-msvc'], '/ws', {}))
      .toBe('/ws/target/x86_64-pc-windows-msvc/release/bundle')
    expect(resolveDesktopBundleRoot(['build', '--debug'], '/ws', {}))
      .toBe('/ws/target/debug/bundle')
    expect(resolveDesktopBundleRoot(['build', '--profile=custom'], '/ws', { CARGO_TARGET_DIR: 'out/cargo' }))
      .toBe('/ws/out/cargo/custom/bundle')
  })

  it('renames localized desktop installer files to Branchloom while preserving macOS .app bundle', () => {
    const { workspace, bundleRoot } = createBundleWorkspace()
    writeFileSync(path.join(bundleRoot, 'nsis/有谱_0.1.12_x64-setup.exe'), 'exe')
    writeFileSync(path.join(bundleRoot, 'dmg/有谱_0.1.12_aarch64.dmg'), 'dmg')
    writeFileSync(path.join(bundleRoot, 'deb/有谱_0.1.12_amd64.deb'), 'deb')
    writeFileSync(path.join(bundleRoot, 'appimage/有谱_0.1.12_amd64.AppImage'), 'appimage')

    const renamed = normalizeDesktopBundleFilenames({
      args: ['build', '--target', 'x86_64-pc-windows-msvc', '--bundles', 'nsis'],
      workspaceDirectory: workspace,
      env: {},
    })

    expect(renamed.map(({ to }) => path.basename(to)).sort()).toEqual([
      'Branchloom_0.1.12_aarch64.dmg',
      'Branchloom_0.1.12_amd64.AppImage',
      'Branchloom_0.1.12_amd64.deb',
      'Branchloom_0.1.12_x64-setup.exe',
    ])
    expect(existsSync(path.join(bundleRoot, 'nsis/有谱_0.1.12_x64-setup.exe'))).toBe(false)
    expect(existsSync(path.join(bundleRoot, 'nsis/Branchloom_0.1.12_x64-setup.exe'))).toBe(true)
    expect(existsSync(path.join(bundleRoot, 'macos/有谱.app'))).toBe(true)
  })

  it('skips renaming in GitHub Actions unless explicitly enabled', () => {
    const { workspace, bundleRoot } = createBundleWorkspace({ targetTriple: '' })
    writeFileSync(path.join(bundleRoot, 'nsis/有谱_0.1.12_x64-setup.exe'), 'exe')

    expect(normalizeDesktopBundleFilenames({
      args: ['build'],
      workspaceDirectory: workspace,
      env: { GITHUB_ACTIONS: 'true' },
    })).toEqual([])
    expect(existsSync(path.join(bundleRoot, 'nsis/有谱_0.1.12_x64-setup.exe'))).toBe(true)

    const forced = normalizeDesktopBundleFilenames({
      args: ['build'],
      workspaceDirectory: workspace,
      env: { GITHUB_ACTIONS: 'true', BRANCHLOOM_RENAME_BUNDLES_IN_CI: '1' },
    })
    expect(forced).toHaveLength(1)
    expect(existsSync(path.join(bundleRoot, 'nsis/Branchloom_0.1.12_x64-setup.exe'))).toBe(true)
  })
})
