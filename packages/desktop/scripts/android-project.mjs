import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import path from 'node:path'

const BLP_INTENT_MARKER = '<!-- branchloom:blp-file-association -->'
const BLP_INTENT_BLOCK = `            ${BLP_INTENT_MARKER}
            <intent-filter>
                <action android:name="android.intent.action.VIEW" />
                <category android:name="android.intent.category.DEFAULT" />
                <category android:name="android.intent.category.BROWSABLE" />
                <data android:scheme="content" android:mimeType="application/vnd.branchloom.project+zip" />
                <data android:scheme="file" android:mimeType="application/vnd.branchloom.project+zip" />
            </intent-filter>
            <intent-filter>
                <action android:name="android.intent.action.VIEW" />
                <category android:name="android.intent.category.DEFAULT" />
                <category android:name="android.intent.category.BROWSABLE" />
                <data android:scheme="content" android:host="*" android:mimeType="application/octet-stream" android:pathPattern=".*\\\\.blp" />
                <data android:scheme="content" android:host="*" android:mimeType="application/zip" android:pathPattern=".*\\\\.blp" />
                <data android:scheme="file" android:host="*" android:mimeType="*/*" android:pathPattern=".*\\\\.blp" />
            </intent-filter>
            <intent-filter>
                <action android:name="android.intent.action.SEND" />
                <category android:name="android.intent.category.DEFAULT" />
                <data android:mimeType="application/vnd.branchloom.project+zip" />
                <data android:mimeType="application/octet-stream" />
            </intent-filter>`

export function patchAndroidManifestForBlp(manifest) {
  if (!manifest.includes('<activity')) return manifest
  let updated = manifest
  if (!updated.includes('android:launchMode=')) {
    updated = updated.replace(
      /<activity\b([^>]*android:name="[^"]*MainActivity"[^>]*)>/,
      '<activity$1 android:launchMode="singleTask">',
    )
  }
  if (!updated.includes(BLP_INTENT_MARKER)) {
    updated = updated.replace('</activity>', `${BLP_INTENT_BLOCK}\n        </activity>`)
  }
  return updated
}

export function syncAndroidProject(workspaceDirectory) {
  const tauriDirectory = path.join(workspaceDirectory, 'packages/desktop/src-tauri')
  const androidDirectory = path.join(tauriDirectory, 'gen/android')
  const activityPath = 'app/src/main/java/app/branchloom/mobile/MainActivity.kt'
  const manifestPath = path.join(androidDirectory, 'app/src/main/AndroidManifest.xml')
  if (!existsSync(manifestPath)
      || !existsSync(path.join(androidDirectory, activityPath))) {
    throw new Error('Android 项目尚未初始化或包名不匹配，请先运行 pnpm android:init。')
  }

  // Keep owned native sources outside gen so android:init can always restore them.
  const files = [
    ['MainActivity.kt', activityPath],
    ['themes.xml', 'app/src/main/res/values/themes.xml'],
    ['themes.xml', 'app/src/main/res/values-night/themes.xml'],
  ]
  for (const [source, relativeTarget] of files) {
    const contents = readFileSync(path.join(tauriDirectory, 'android', source), 'utf8')
    const target = path.join(androidDirectory, relativeTarget)
    if (!existsSync(target) || readFileSync(target, 'utf8') !== contents) {
      mkdirSync(path.dirname(target), { recursive: true })
      writeFileSync(target, contents)
    }
  }

  const currentManifest = readFileSync(manifestPath, 'utf8')
  const patchedManifest = patchAndroidManifestForBlp(currentManifest)
  if (patchedManifest !== currentManifest) {
    writeFileSync(manifestPath, patchedManifest)
  }
}

export async function runWithAndroidProject(args, workspaceDirectory, run) {
  const commandIndex = args.findIndex((arg) => !arg.startsWith('-'))
  const [platform, command] = args.slice(commandIndex)
  const help = args.some((arg) => ['--help', '-h', '--version', '-V'].includes(arg))
  const android = platform === 'android' && !help
  if (android && ['build', 'dev', 'android-studio-script'].includes(command)) {
    syncAndroidProject(workspaceDirectory)
  }
  await run(args)
  if (android && command === 'init') syncAndroidProject(workspaceDirectory)
}
