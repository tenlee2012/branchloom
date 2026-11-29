import { DOMWrapper, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createAppRouter } from '../../app/router'
import { useSessionStore } from '../../app/stores/session'
import type { BranchloomRepository, RelationType } from '../../shared/domain/types'
import { BrowserPrototypeRepository } from '../../shared/repository/BrowserPrototypeRepository'
import { branchloomRepositoryKey } from '../../shared/repository/injection'
import type { PrototypeStorage } from '../../shared/repository/storage'
import RelationTypesView from './views/RelationTypesView.vue'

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
  let id = 0
  return new BrowserPrototypeRepository({
    storage: new MemoryStorage(),
    clock: () => new Date('2032-05-06T07:08:09.000Z'),
    idFactory: () => `rt-test-${++id}`,
  })
}

async function mountView(repository: BranchloomRepository = makeRepository()) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const router = createAppRouter('memory')
  await router.push(`/project/${PROJECT_ID}/manage/relation-types`)
  await router.isReady()
  useSessionStore(pinia).openProject(await repository.getProject(PROJECT_ID))
  const wrapper = mount(RelationTypesView, {
    attachTo: document.body,
    global: {
      plugins: [pinia, router],
      provide: { [branchloomRepositoryKey as symbol]: repository },
      stubs: { Teleport: true },
    },
  })
  wrappers.push(wrapper)
  await flushPromises()
  return { wrapper, router, repository }
}

afterEach(() => {
  for (const wrapper of wrappers.splice(0).reverse()) wrapper.unmount()
  document.body.innerHTML = ''
  vi.restoreAllMocks()
})

describe('relation types management view', () => {
  it('shows empty state guidance, imports presets with created/skipped feedback, and groups by topology', async () => {
    const repository = makeRepository()
    const { wrapper } = await mountView(repository)

    expect(wrapper.text()).toContain('暂无自定义关系类型')
    await wrapper.get('button[name="导入预设"]').trigger('click')
    await flushPromises()

    const dialog = wrapper.get('[role="dialog"]')
    expect(dialog.text()).toContain('常规宗族与社会')
    expect(dialog.text()).toContain('神话与文学人物网')
    await dialog.get('[data-preset-key="myth-literature"] button').trigger('click')
    await flushPromises()

    expect(wrapper.get('.relation-types-view__status').text()).toContain('已导入 6 个关系类型')
    expect(wrapper.get('[data-topology-group="parent"]').text()).toContain('二次孕育')
    expect(wrapper.get('[data-topology-group="association"]').text()).toContain('师徒')
    expect(wrapper.get('[data-topology-group="association"]').text()).toContain('宿敌')

    // Re-importing the same preset reports all skipped
    ;(wrapper.vm as unknown as { openImportPreset(): void }).openImportPreset()
    await flushPromises()
    await wrapper.get('[role="dialog"] [data-preset-key="myth-literature"] button').trigger('click')
    await flushPromises()
    expect(wrapper.get('.relation-types-view__status').text()).toContain('所有预设类型均已存在')
  })

  it('creates, reorders, locks topology/direction when referenced, inspects references, and protects hard delete', async () => {
    const repository = makeRepository()
    const first: RelationType = await repository.saveRelationType({
      id: 'rt-mentor',
      projectId: PROJECT_ID,
      topology: 'association',
      name: '师徒',
      direction: 'directed',
      fromRole: '师父',
      toRole: '徒弟',
      lineStyle: 'dash_dot',
      colorToken: 'amber',
      description: '师承引导',
      sortOrder: 10,
      createdAt: '2032-05-06T07:08:09.000Z',
      updatedAt: '2032-05-06T07:08:09.000Z',
    })
    await repository.saveRelationType({
      id: 'rt-rival',
      projectId: PROJECT_ID,
      topology: 'association',
      name: '宿敌',
      direction: 'symmetric',
      fromRole: '',
      toRole: '',
      lineStyle: 'dotted',
      colorToken: 'red',
      description: '',
      sortOrder: 20,
      createdAt: '2032-05-06T07:08:09.000Z',
      updatedAt: '2032-05-06T07:08:09.000Z',
    })
    await repository.saveRelationship({
      id: 'rel-mentor-1',
      projectId: PROJECT_ID,
      category: 'association',
      type: 'custom',
      relationTypeId: first.id,
      fromPersonId: 'person-lin-hai',
      toPersonId: 'person-lin-chen',
      certainty: 'legendary',
      tradition: '典籍记载',
      notes: '传道授业',
      sourceIds: [],
    })

    const { wrapper } = await mountView(repository)

    // Verify usage count & reorder
    const mentorCard = wrapper.get('[data-relation-type-id="rt-mentor"]')
    expect(mentorCard.text()).toContain('引用关系 1 条')
    expect(mentorCard.text()).toContain('师父 → 徒弟')

    const rivalCard = wrapper.get('[data-relation-type-id="rt-rival"]')
    await rivalCard.get('button[aria-label="上移：宿敌"]').trigger('click')
    await flushPromises()
    const orderedIds = wrapper
      .findAll('[data-topology-group="association"] [data-relation-type-id]')
      .map((node) => node.attributes('data-relation-type-id'))
    expect(orderedIds).toEqual(['rt-rival', 'rt-mentor'])

    // Editing a referenced type locks topology and direction
    await wrapper.get('[data-relation-type-id="rt-mentor"] button[aria-label="编辑关系类型：师徒"]').trigger('click')
    await flushPromises()
    const drawer = wrapper.get('[role="dialog"]')
    expect(drawer.text()).toContain('已被人物关系引用，拓扑分类与方向性已锁定。')
    expect(drawer.get('select[name="topology"]').attributes('disabled')).toBeDefined()
    expect(drawer.get('select[name="direction"]').attributes('disabled')).toBeDefined()
    await drawer.get('button[aria-label="关闭"]').trigger('click')
    await flushPromises()

    // Protected delete blocks when referenced by relationships and jumps to references
    await wrapper.get('[data-relation-type-id="rt-mentor"] button[aria-label="删除关系类型：师徒"]').trigger('click')
    await flushPromises()
    const deleteDialog = wrapper.get('[role="dialog"]')
    expect(deleteDialog.text()).toContain('无法删除正在使用的关系类型')
    expect(deleteDialog.text()).toContain('仍被 1 条人物关系引用')
    expect(deleteDialog.find('button[name="确认删除"]').exists()).toBe(false)

    await deleteDialog.get('button[name="查看引用"]').trigger('click')
    await flushPromises()
    const refsDialog = wrapper.get('[role="dialog"]')
    expect(refsDialog.text()).toContain('林海（师父） → 林晨（徒弟）')
    expect(refsDialog.text()).toContain('典籍记载')
    await refsDialog.get('button[aria-label="关闭"]').trigger('click')
    await flushPromises()

    // Delete warning when only publication plans reference the type, still allowing confirmed delete
    vi.spyOn(repository, 'getRelationTypeUsage').mockResolvedValueOnce({
      relationships: 0,
      publicationPlans: 2,
    })
    await wrapper.get('[data-relation-type-id="rt-rival"] button[aria-label="删除关系类型：宿敌"]').trigger('click')
    await flushPromises()
    const planWarnDialog = wrapper.get('[role="dialog"]')
    expect(planWarnDialog.text()).toContain('被 2 套编印方案引用')
    await planWarnDialog.get('button[name="确认删除"]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-relation-type-id="rt-rival"]').exists()).toBe(false)
    expect((await repository.listRelationTypes(PROJECT_ID)).map(({ id }) => id)).toEqual(['rt-mentor'])
  })

  it('recovers cleanly from a read failure', async () => {
    const repository = makeRepository()
    const listSpy = vi.spyOn(repository, 'listRelationTypes').mockRejectedValueOnce(new Error('词表读取异常'))
    const { wrapper } = await mountView(repository)

    expect(wrapper.get('[role="alert"]').text()).toContain('词表读取异常')
    listSpy.mockRestore()
    await wrapper.get('[role="alert"] button').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('暂无自定义关系类型')
    expect(new DOMWrapper(document.body).find('[role="alert"]').exists()).toBe(false)
  })
})
