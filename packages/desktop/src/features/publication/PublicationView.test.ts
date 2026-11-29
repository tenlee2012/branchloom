import { flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createAppRouter } from '../../app/router'
import { BrowserPrototypeRepository } from '../../shared/repository/BrowserPrototypeRepository'
import { branchloomRepositoryKey } from '../../shared/repository/injection'
import type { BranchloomRepository, RelationType } from '../../shared/domain/types'
import type { PublicationContext, PublicationPlan, PublicationRequest } from '../../shared/domain/publication'
import type { PrototypeStorage } from '../../shared/repository/storage'
import PublicationView from './views/PublicationView.vue'

class MemoryStorage implements PrototypeStorage {
  private readonly values = new Map<string, string>()
  get length() { return this.values.size }
  clear() { this.values.clear() }
  getItem(key: string) { return this.values.get(key) ?? null }
  key(index: number) { return [...this.values.keys()][index] ?? null }
  removeItem(key: string) { this.values.delete(key) }
  setItem(key: string, value: string) { this.values.set(key, value) }
}

const wrappers: Array<{ unmount(): void }> = []
afterEach(() => {
  wrappers.splice(0).forEach((wrapper) => wrapper.unmount())
  document.body.innerHTML = ''
})

const SAMPLE_RELATION_TYPES: RelationType[] = [
  {
    id: 'rt-pub-gestation',
    projectId: 'project-demo-family',
    topology: 'parent',
    name: '二次孕育',
    direction: 'directed',
    fromRole: '孕育者',
    toRole: '所孕育者',
    lineStyle: 'long_dashed',
    colorToken: 'amber',
    description: '',
    sortOrder: 5,
    createdAt: '2026-11-23T00:00:00.000Z',
    updatedAt: '2026-11-23T00:00:00.000Z',
  },
  {
    id: 'rt-pub-mentor',
    projectId: 'project-demo-family',
    topology: 'association',
    name: '师徒',
    direction: 'directed',
    fromRole: '师父',
    toRole: '徒弟',
    lineStyle: 'dash_dot',
    colorToken: 'blue',
    description: '',
    sortOrder: 10,
    createdAt: '2026-11-23T00:00:00.000Z',
    updatedAt: '2026-11-23T00:00:00.000Z',
  },
  {
    id: 'rt-pub-rival',
    projectId: 'project-demo-family',
    topology: 'association',
    name: '宿敌',
    direction: 'symmetric',
    fromRole: '',
    toRole: '',
    lineStyle: 'dotted',
    colorToken: 'red',
    description: '',
    sortOrder: 20,
    createdAt: '2026-11-23T00:00:00.000Z',
    updatedAt: '2026-11-23T00:00:00.000Z',
  },
]

async function mountPublication(options: { relationTypes?: RelationType[] } = {}) {
  const base = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
  const relationTypes = options.relationTypes ?? SAMPLE_RELATION_TYPES
  for (const rt of relationTypes) {
    await base.saveRelationType(rt)
  }

  let savedPlans: PublicationPlan[] = []
  let revision = 1
  const startedPlans: PublicationPlan[] = []
  const savedRequests: PublicationPlan[] = []

  const publicationSpy = vi.fn(async <T = unknown>(input: PublicationRequest): Promise<T> => {
    if (input.operation === 'context') {
      const ctx = await base.publication<PublicationContext>(input)
      return {
        ...ctx,
        revision,
        project: { ...ctx.project, publicationPlans: savedPlans },
      } as T
    }
    if (input.operation === 'savePlan' && input.plan) {
      revision += 1
      savedRequests.push(input.plan)
      savedPlans = savedPlans.some((p) => p.id === input.plan!.id)
        ? savedPlans.map((p) => (p.id === input.plan!.id ? input.plan! : p))
        : [...savedPlans, input.plan]
      return { revision, plans: savedPlans } as T
    }
    if (input.operation === 'start' && input.plan) {
      startedPlans.push(input.plan)
      return { jobId: `job-${startedPlans.length}`, revision } as T
    }
    if (input.operation === 'status') {
      return {
        state: 'ready',
        stage: '可校对与保存',
        completed: 1,
        total: 1,
        revision,
        pages: 2,
        bytes: 4096,
        error: null,
        stale: false,
      } as T
    }
    if (input.operation === 'report') {
      return {
        people: 4,
        relationships: 5,
        branches: 1,
        pages: 2,
        bytes: 4096,
        elapsedMs: 120,
        entries: [],
        excluded: [],
        issues: [],
      } as T
    }
    if (input.operation === 'release') {
      return null as T
    }
    throw new Error(`Unexpected publication op: ${input.operation}`)
  })

  const repository = new Proxy(base, {
    get(target, property) {
      if (property === 'publication') return publicationSpy
      const value = Reflect.get(target, property, target) as unknown
      return typeof value === 'function' ? value.bind(target) : value
    },
  }) as BranchloomRepository

  const router = createAppRouter('memory')
  await router.push('/project/project-demo-family/manage/publication')
  await router.isReady()
  const wrapper = mount(PublicationView, {
    attachTo: document.body,
    global: {
      plugins: [createPinia(), router],
      provide: { [branchloomRepositoryKey as symbol]: repository },
      stubs: {
        PdfPreview: {
          name: 'PdfPreview',
          props: ['projectId', 'jobId', 'bytes'],
          template: '<div data-testid="pdf-preview">PDF {{ jobId }}</div>',
        },
      },
    },
  })
  wrappers.push(wrapper)
  await flushPromises()
  return { wrapper, publicationSpy, startedPlans, savedRequests }
}

describe('PublicationView', () => {
  it('edits scope association controls, custom relation filters, and chart settings and saves them in the plan', async () => {
    const { wrapper, savedRequests } = await mountPublication()

    // Parent types include 'custom'
    expect(wrapper.find('input[type="checkbox"][value="custom"]').exists()).toBe(true)

    // Scope association mode & custom relation filter
    await wrapper.get('select[name="associationMode"]').setValue('oneHop')
    const scopeFilterFieldset = wrapper.get('fieldset[name="customRelationTypeIds"]')
    expect(scopeFilterFieldset.text()).toContain('师徒')
    expect(scopeFilterFieldset.text()).toContain('二次孕育')
    await scopeFilterFieldset.get('input[value="rt-pub-mentor"]').setValue(true)

    // Chart layout, association display, association line types, color mode, edge labels
    await wrapper.get('select[name="chartLayout"]').setValue('network')
    await wrapper.get('select[name="associationDisplay"]').setValue('linesAndCards')
    const lineTypeFieldset = wrapper.get('fieldset[name="associationLineTypeIds"]')
    expect(lineTypeFieldset.text()).toContain('师徒')
    expect(lineTypeFieldset.text()).toContain('宿敌')
    expect(lineTypeFieldset.text()).not.toContain('二次孕育')
    await lineTypeFieldset.get('input[value="rt-pub-rival"]').setValue(true)
    await wrapper.get('input[name="chart-color-mode"][value="color"]').setValue(true)
    await wrapper.get('input[name="showEdgeLabels"]').setValue(false)

    // Save plan and verify payload
    const saveButton = wrapper.findAll('button').find((btn) => btn.text().startsWith('保存方案'))!
    await saveButton.trigger('click')
    await flushPromises()

    expect(savedRequests).toHaveLength(1)
    expect(savedRequests[0]?.scope).toMatchObject({
      associationMode: 'oneHop',
      customRelationTypeIds: ['rt-pub-mentor'],
    })
    expect(savedRequests[0]?.scope.parentTypes).toContain('custom')
    expect(savedRequests[0]?.chart).toMatchObject({
      layout: 'network',
      associationDisplay: 'linesAndCards',
      associationLineTypeIds: ['rt-pub-rival'],
      colorMode: 'color',
      showEdgeLabels: false,
    })
  })

  it('shows the inline fallback notice when standalone chart format uses biographiesOnly', async () => {
    const { wrapper } = await mountPublication()

    // In modern book format, biographiesOnly does NOT show standalone chart fallback notice
    await wrapper.get('select[name="associationDisplay"]').setValue('biographiesOnly')
    expect(wrapper.find('fieldset[name="associationLineTypeIds"]').exists()).toBe(false)
    expect(wrapper.text()).not.toContain('独立挂图不含人物传记章节')

    // Switching format to standalone chart triggers the inline fallback notice
    await wrapper.get('input[name="publication-format"][value="chart"]').setValue(true)
    expect(wrapper.text()).toContain('独立挂图不含人物传记章节，“仅在人物传记详列”将自动回退为“仅卡片列出关联”。')
    expect(wrapper.find('fieldset[name="associationLineTypeIds"]').exists()).toBe(false)

    // Switching associationDisplay to linesAndCards clears notice and reveals line type selector
    await wrapper.get('select[name="associationDisplay"]').setValue('linesAndCards')
    expect(wrapper.text()).not.toContain('独立挂图不含人物传记章节')
    expect(wrapper.find('fieldset[name="associationLineTypeIds"]').exists()).toBe(true)
  })

  it('marks an existing ready PDF preview as stale when any new scope or chart option changes', async () => {
    const { wrapper } = await mountPublication()

    const generateButton = wrapper.findAll('button').find((btn) => btn.text().includes('生成 PDF'))!
    await generateButton.trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-testid="pdf-preview"]').exists()).toBe(true)
    const savePdfButton = wrapper.findAll('button').find((btn) => btn.text().includes('保存 PDF'))!
    expect((savePdfButton.element as HTMLButtonElement).disabled).toBe(false)

    // Changing chart color mode invalidates preview
    await wrapper.get('input[name="chart-color-mode"][value="color"]').setValue(true)
    await flushPromises()
    expect(wrapper.text()).toContain('方案或资料已变化，请重新生成后再校对和保存。')
    expect(wrapper.find('[data-testid="pdf-preview"]').exists()).toBe(false)
    expect((savePdfButton.element as HTMLButtonElement).disabled).toBe(true)

    // Regenerate, then test associationMode invalidation
    const regenerateButton = wrapper.findAll('button').find((btn) => btn.text().includes('重新生成'))!
    await regenerateButton.trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid="pdf-preview"]').exists()).toBe(true)

    await wrapper.get('select[name="associationMode"]').setValue('withinSelected')
    await flushPromises()
    expect(wrapper.text()).toContain('方案或资料已变化，请重新生成后再校对和保存。')
    expect(wrapper.find('[data-testid="pdf-preview"]').exists()).toBe(false)
  })

  it('keeps settings and preview panes switchable for narrow-screen layouts', async () => {
    const { wrapper } = await mountPublication()

    const workspace = wrapper.get('.publication__workspace')
    expect(workspace.attributes('data-pane')).toBe('settings')

    const previewToggle = wrapper.get('.publication__switch button:nth-child(2)')
    await previewToggle.trigger('click')
    expect(workspace.attributes('data-pane')).toBe('preview')
    expect(previewToggle.attributes('aria-pressed')).toBe('true')

    const settingsToggle = wrapper.get('.publication__switch button:nth-child(1)')
    await settingsToggle.trigger('click')
    expect(workspace.attributes('data-pane')).toBe('settings')
    expect(wrapper.find('select[name="chartLayout"]').exists()).toBe(true)
  })
})
