import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createAppRouter } from '../../../app/router'
import { BrowserPrototypeRepository } from '../../../shared/repository/BrowserPrototypeRepository'
import { branchloomRepositoryKey } from '../../../shared/repository/injection'
import type { PrototypeStorage } from '../../../shared/repository/storage'
import ExchangeView from './ExchangeView.vue'

const mocks = vi.hoisted(() => ({
  save: vi.fn<() => Promise<string | null>>(() => Promise.resolve('/tmp/export-test.ged')),
  open: vi.fn<() => Promise<string | null>>(() => Promise.resolve(null)),
  supportsProjectArchives: vi.fn(() => true),
  exportProjectGedcom: vi.fn(),
}))

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: mocks.open,
  save: mocks.save,
}))

vi.mock('../../../shared/repository/TauriRepository', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../../shared/repository/TauriRepository')>()
  return {
    ...actual,
    supportsProjectArchives: mocks.supportsProjectArchives,
    exportProjectGedcom: mocks.exportProjectGedcom,
  }
})

const PROJECT_ID = 'project-demo-family'
const wrappers: VueWrapper[] = []

class MemoryStorage implements PrototypeStorage {
  private readonly values = new Map<string, string>()
  get length() { return this.values.size }
  clear() { this.values.clear() }
  getItem(key: string) { return this.values.get(key) ?? null }
  key(index: number) { return [...this.values.keys()][index] ?? null }
  removeItem(key: string) { this.values.delete(key) }
  setItem(key: string, value: string) { this.values.set(key, value) }
}

function makeRepository() {
  return new BrowserPrototypeRepository({ storage: new MemoryStorage() })
}

async function mountExchange(repository = makeRepository()) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const router = createAppRouter('memory')
  await router.push(`/project/${PROJECT_ID}/manage/exchange`)
  await router.isReady()
  const wrapper = mount(ExchangeView, {
    attachTo: document.body,
    global: {
      plugins: [pinia, router],
      provide: { [branchloomRepositoryKey as symbol]: repository },
    },
  })
  wrappers.push(wrapper)
  await flushPromises()
  return { wrapper, repository }
}

afterEach(() => {
  for (const wrapper of wrappers.splice(0).reverse()) wrapper.unmount()
  document.body.innerHTML = ''
  vi.clearAllMocks()
})

describe('ExchangeView GEDCOM custom relationship loss notices', () => {
  it('shows loss preview and export summary when project contains custom or association relationships', async () => {
    const repository = makeRepository()
    const mentorType = await repository.saveRelationType({
      id: 'rt-gedcom-mentor',
      projectId: PROJECT_ID,
      topology: 'association',
      name: '师徒',
      direction: 'directed',
      fromRole: '师父',
      toRole: '徒弟',
      lineStyle: 'dash_dot',
      colorToken: 'amber',
      description: '',
      sortOrder: 10,
      createdAt: '2032-03-04T05:06:07.000Z',
      updatedAt: '2032-03-04T05:06:07.000Z',
    })
    await repository.saveRelationship({
      id: 'rel-gedcom-assoc',
      projectId: PROJECT_ID,
      category: 'association',
      type: 'custom',
      relationTypeId: mentorType.id,
      fromPersonId: 'person-lin-hai',
      toPersonId: 'person-lin-chen',
      notes: '',
      sourceIds: [],
    })
    mocks.exportProjectGedcom.mockResolvedValue({
      people: 12,
      relationships: 13,
      places: 4,
      skippedCustomRelationships: 1,
      skippedAssociationRelationships: 1,
      skippedRelationTypes: 1,
      skippedRelationshipReason: 'GEDCOM 仅支持标准亲属与伴侣关系；自定义关系词表与非亲属关联关系不会写入 GEDCOM，请使用 .blp 进行完整备份。',
      warnings: [],
    })

    const { wrapper } = await mountExchange(repository)
    await wrapper.findAll('[role="tab"]')[1]!.trigger('click')
    await wrapper.get('input[name="exchangeFormat"][value="gedcom"]').setValue(true)
    await flushPromises()

    const preview = wrapper.get('[data-gedcom-loss-preview]')
    expect(preview.text()).toContain('自定义关系映射提示')
    expect(preview.text()).toContain('包含 1 条自定义或关联关系（其中 1 条非亲属关联）')
    expect(preview.text()).toContain('.blp')

    await wrapper.get('button[name="导出 GEDCOM 文件"]').trigger('click')
    await flushPromises()

    const summary = wrapper.get('[data-gedcom-export-summary]')
    expect(summary.text()).toContain('已跳过 1 条自定义或关联关系')
    expect(summary.text()).toContain('.blp')
  })

  it('omits loss preview when project has no custom relation types or custom relationships', async () => {
    const repository = makeRepository()
    const { wrapper } = await mountExchange(repository)
    await wrapper.findAll('[role="tab"]')[1]!.trigger('click')
    await wrapper.get('input[name="exchangeFormat"][value="gedcom"]').setValue(true)
    await flushPromises()

    expect(wrapper.find('[data-gedcom-loss-preview]').exists()).toBe(false)
  })
})
