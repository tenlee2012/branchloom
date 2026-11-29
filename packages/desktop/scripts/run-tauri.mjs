import { fileURLToPath } from 'node:url'
import { run } from '@tauri-apps/cli'

import { withWorkspaceVersion } from './tauri-version.mjs'
import { runWithAndroidProject } from './android-project.mjs'
import { normalizeDesktopBundleFilenames } from './desktop-bundle-names.mjs'

const workspaceDirectory = fileURLToPath(new URL('../../../', import.meta.url))

try {
  const args = withWorkspaceVersion(process.argv.slice(2), workspaceDirectory)
  await runWithAndroidProject(args, workspaceDirectory, (cliArgs) => run(cliArgs, 'pnpm run tauri'))
  for (const { to } of normalizeDesktopBundleFilenames({ args, workspaceDirectory })) {
    process.stdout.write(`Normalized desktop installer: ${to}\n`)
  }
} catch (error) {
  process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`)
  process.exitCode = 1
}
