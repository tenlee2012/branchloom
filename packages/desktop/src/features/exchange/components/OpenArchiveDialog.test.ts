import { flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createAppRouter } from '../../../app/router'
import { BrowserPrototypeRepository } from '../../../shared/repository/BrowserPrototypeRepository'
import { branchloomRepositoryKey } from '../../../shared/repository/injection'
import type { PrototypeStorage } from '../../../shared/repository/storage'
import type { OpenArchiveRequest, ProjectArchivePreview } from '../../../shared/repository/TauriRepository'
import OpenArchiveDialog, { type OpenArchiveBridge } from './OpenArchiveDialog.vue'

class MemoryStorage implements PrototypeStorage {
  private readonly values = new Map<string, string>()
  get length() { return this.values.size }
  clear() { this.values.clear() }
  getItem(key: string) { return this.values.get(key) ?? null }
  key(index: number) { return [...this.values.keys()][index] ?? null }
  removeItem(key: string) { this.values.delete(key) }
  setItem(key: string, value: string) { this.values.set(key, value) }
}

const mounted: Array<{ unmount: () => void }> = []

afterEach(() => {
  while (mounted.length) mounted.pop()?.unmount()
  document.body.innerHTML = ''
})

async function mountDialog(overrides: Partial<OpenArchiveBridge> = {}) {
  const repository = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
  const router = createAppRouter('memory')
  await router.push('/project/project-demo-family/tree')
  await router.isReady()

  let emitRequests: ((requests: OpenArchiveRequest[]) => void) | null = null
  const bridge: OpenArchiveBridge = {
    takePending: vi.fn(async () => []),
    listen: vi.fn(async (cb) => {
      emitRequests = cb
      return () => { emitRequests = null }
    }),
    preview: vi.fn(async (): Promise<ProjectArchivePreview> => ({
      projectId: 'project-demo-family',
      projectName: '林氏族谱',
      formatVersion: '1.2.0',
      people: 12,
      relationships: 13,
      relationTypes: 4,
      events: 8,
      attachments: 3,
      existingProject: null,
    })),
    importArchive: vi.fn(async () => 'project-demo-family'),
    importAsCopy: vi.fn(async () => 'project-demo-family'),
    dismiss: vi.fn(async () => {}),
    refreshRepository: vi.fn(async () => {}),
    ...overrides,
  }

  const wrapper = mount(OpenArchiveDialog, {
    attachTo: document.body,
    props: { bridge },
    global: {
      plugins: [createPinia(), router],
      provide: { [branchloomRepositoryKey as symbol]: repository },
    },
  })
  mounted.push(wrapper)
  await flushPromises()
  return {
    wrapper,
    bridge,
    router,
    repository,
    emit: (requests: OpenArchiveRequest[]) => emitRequests?.(requests),
  }
}

describe('OpenArchiveDialog', () => {
  it('previews a non-conflicting .blp archive and imports it on confirmation', async () => {
    const { bridge, router } = await mountDialog({
      takePending: vi.fn(async () => [
        { path: '/tmp/family.blp', displayName: 'family.blp', staged: false },
      ]),
    })
    await flushPromises()

    const dialog = document.body.querySelector('[role="dialog"]')
    expect(dialog?.textContent).toContain('family.blp')
    expect(dialog?.textContent).toContain('林氏族谱')
    expect(dialog?.textContent).toContain('v1.2.0')

    const confirmBtn = Array.from(document.body.querySelectorAll('button'))
      .find((btn) => btn.textContent?.includes('导入并打开'))
    expect(confirmBtn).toBeTruthy()
    confirmBtn!.click()
    await flushPromises()

    expect(bridge.importArchive).toHaveBeenCalledWith('/tmp/family.blp', false)
    expect(bridge.refreshRepository).toHaveBeenCalledOnce()
    await vi.waitFor(() => expect(router.currentRoute.value.name).toBe('project-overview'))
    expect(document.body.querySelector('[role="dialog"]')).toBeNull()
  })

  it('defaults conflicting .blp to save-as-new copy with editable project name', async () => {
    const { bridge, router } = await mountDialog({
      takePending: vi.fn(async () => [
        { path: '/tmp/conflict.blp', displayName: 'conflict.blp', staged: true },
      ]),
      preview: vi.fn(async () => ({
        projectId: 'project-demo-family',
        projectName: '林氏族谱',
        formatVersion: '1.2.0',
        people: 12,
        relationships: 13,
        relationTypes: 4,
        events: 8,
        attachments: 3,
        existingProject: {
          id: 'project-demo-family',
          name: '林氏家谱示例',
          updatedAt: '2026-11-24T10:00:00Z',
        },
      })),
    })
    await flushPromises()

    const input = document.body.querySelector('input[name="copyProjectName"]') as HTMLInputElement
    expect(input).toBeTruthy()
    expect(input.value).toBe('林氏族谱（副本）')
    input.value = '林氏族谱 2026 副本'
    input.dispatchEvent(new Event('input'))
    await flushPromises()

    const saveCopyBtn = Array.from(document.body.querySelectorAll('button'))
      .find((btn) => btn.textContent?.includes('另存为新项目并打开'))
    expect(saveCopyBtn?.disabled).toBe(false)
    saveCopyBtn!.click()
    await flushPromises()

    expect(bridge.importAsCopy).toHaveBeenCalledWith('/tmp/conflict.blp', '林氏族谱 2026 副本')
    expect(bridge.importArchive).not.toHaveBeenCalled()
    await vi.waitFor(() => expect(router.currentRoute.value.name).toBe('project-overview'))
  })

  it('guards overwrite behind explicit confirmation checkbox and supports opening existing project', async () => {
    const conflictPreview: ProjectArchivePreview = {
      projectId: 'project-demo-family',
      projectName: '林氏族谱',
      formatVersion: '1.2.0',
      people: 12,
      relationships: 13,
      relationTypes: 0,
      events: 8,
      attachments: 0,
      existingProject: {
        id: 'project-demo-family',
        name: '林氏家谱示例',
        updatedAt: '2026-11-24T10:00:00Z',
      },
    }
    const { bridge, emit, router } = await mountDialog({
      preview: vi.fn(async () => conflictPreview),
    })

    emit([
      { path: '/tmp/first.blp', displayName: 'first.blp', staged: true },
      { path: '/tmp/second.blp', displayName: 'second.blp', staged: true },
    ])
    await flushPromises()

    expect(document.body.textContent).toContain('还有 1 个待打开的项目包')

    // Choose overwrite -> submit button disabled until checkbox checked
    const overwriteRadio = document.body.querySelector('input[value="overwrite"]') as HTMLInputElement
    overwriteRadio.checked = true
    overwriteRadio.dispatchEvent(new Event('change'))
    await flushPromises()

    const submitOverwrite = Array.from(document.body.querySelectorAll('button'))
      .find((btn) => btn.textContent?.includes('覆盖导入并打开')) as HTMLButtonElement
    expect(submitOverwrite.disabled).toBe(true)

    const confirmBox = document.body.querySelector('input[name="confirmOverwrite"]') as HTMLInputElement
    confirmBox.checked = true
    confirmBox.dispatchEvent(new Event('change'))
    await flushPromises()
    expect(submitOverwrite.disabled).toBe(false)

    submitOverwrite.click()
    await flushPromises()
    expect(bridge.importArchive).toHaveBeenCalledWith('/tmp/first.blp', true)

    // Second queued item opens next: choose "open-existing"
    expect(document.body.textContent).toContain('second.blp')
    const openExistingRadio = document.body.querySelector('input[value="open-existing"]') as HTMLInputElement
    openExistingRadio.checked = true
    openExistingRadio.dispatchEvent(new Event('change'))
    await flushPromises()

    const openBtn = Array.from(document.body.querySelectorAll('button'))
      .find((btn) => btn.textContent?.includes('打开本地现有项目')) as HTMLButtonElement
    openBtn.click()
    await flushPromises()

    expect(bridge.dismiss).toHaveBeenCalledWith('/tmp/second.blp')
    expect(router.currentRoute.value.name).toBe('project-tree')
    expect(document.body.querySelector('[role="dialog"]')).toBeNull()
  })

  it('shows clear error and cleans up staged file when archive preview fails', async () => {
    const { bridge } = await mountDialog({
      takePending: vi.fn(async () => [
        { path: '/tmp/broken.blp', displayName: 'broken.blp', staged: true },
      ]),
      preview: vi.fn(async () => {
        throw new Error('无法读取 Branchloom 项目包：invalid zip archive')
      }),
    })
    await flushPromises()

    const alert = document.body.querySelector('[role="alert"]')
    expect(alert?.textContent).toContain('invalid zip archive')

    const closeBtn = Array.from(document.body.querySelectorAll('button'))
      .find((btn) => btn.textContent?.trim() === '关闭') as HTMLButtonElement
    closeBtn.click()
    await flushPromises()

    expect(bridge.dismiss).toHaveBeenCalledWith('/tmp/broken.blp')
    expect(document.body.querySelector('[role="dialog"]')).toBeNull()
  })
})
