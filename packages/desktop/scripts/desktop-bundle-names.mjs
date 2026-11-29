import { existsSync, readFileSync, readdirSync, renameSync, rmSync, statSync } from 'node:fs'
import path from 'node:path'

const INSTALLER_SUBDIRECTORIES = ['nsis', 'msi', 'dmg', 'appimage', 'deb', 'rpm']
const ASCII_PRINTABLE_PATTERN = /^[\x20-\x7E]+$/

function readOptionValue(args, name) {
  for (let index = 0; index < args.length; index += 1) {
    const arg = args[index]
    if (arg === '--') break
    if (arg === name) return args[index + 1]
    if (arg.startsWith(`${name}=`)) return arg.slice(name.length + 1)
  }
  return undefined
}

function hasFlag(args, ...names) {
  for (const arg of args) {
    if (arg === '--') break
    if (names.includes(arg)) return true
  }
  return false
}

export function isDesktopBuildArgs(args) {
  if (hasFlag(args, '--help', '-h', '--version', '-V', '--no-bundle')) return false
  const commandIndex = args.findIndex((arg) => arg !== '--' && !arg.startsWith('-'))
  return commandIndex >= 0 && args[commandIndex] === 'build'
}

export function resolveDesktopBundleRoot(args, workspaceDirectory, env = process.env) {
  const target = readOptionValue(args, '--target') ?? readOptionValue(args, '-t')
  let profile = 'release'
  if (hasFlag(args, '--debug', '-d')) {
    profile = 'debug'
  } else {
    const explicitProfile = readOptionValue(args, '--profile')
    if (explicitProfile) profile = explicitProfile
  }
  const targetBase = env.CARGO_TARGET_DIR
    ? path.resolve(workspaceDirectory, env.CARGO_TARGET_DIR)
    : path.join(workspaceDirectory, 'target')
  return path.join(targetBase, ...(target ? [target] : []), profile, 'bundle')
}

export function normalizeDesktopBundleFilenames({
  args,
  workspaceDirectory,
  env = process.env,
  asciiProductName = 'Branchloom',
}) {
  if (!isDesktopBuildArgs(args)) return []
  if (env.GITHUB_ACTIONS === 'true' && env.BRANCHLOOM_RENAME_BUNDLES_IN_CI !== '1') {
    return []
  }

  const configPath = path.join(workspaceDirectory, 'packages/desktop/src-tauri/tauri.conf.json')
  if (!existsSync(configPath)) return []
  const config = JSON.parse(readFileSync(configPath, 'utf8'))
  const productName = typeof config.productName === 'string' ? config.productName.trim() : ''
  if (!productName || productName === asciiProductName || ASCII_PRINTABLE_PATTERN.test(productName)) {
    return []
  }

  const bundleRoot = resolveDesktopBundleRoot(args, workspaceDirectory, env)
  if (!existsSync(bundleRoot)) return []

  const renamed = []
  for (const subdirectory of INSTALLER_SUBDIRECTORIES) {
    const directory = path.join(bundleRoot, subdirectory)
    if (!existsSync(directory)) continue

    for (const entry of readdirSync(directory, { withFileTypes: true })) {
      if (!entry.isFile() || !entry.name.startsWith(productName)) continue
      const suffix = entry.name.slice(productName.length)
      if (!suffix || !['_', '-', ' ', '.'].includes(suffix[0])) continue

      const from = path.join(directory, entry.name)
      const to = path.join(directory, `${asciiProductName}${suffix}`)
      if (!statSync(from).isFile()) continue
      if (existsSync(to)) rmSync(to, { force: true })
      renameSync(from, to)
      renamed.push({ from, to })
    }
  }
  return renamed
}
