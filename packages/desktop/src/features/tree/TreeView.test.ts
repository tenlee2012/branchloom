import { DOMWrapper, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { afterEach, describe, expect, it, vi } from 'vitest'
import cytoscape from 'cytoscape'
import { createAppRouter } from '../../app/router'
import { useNotificationsStore } from '../../app/stores/notifications'
import { useSessionStore } from '../../app/stores/session'
import { BrowserPrototypeRepository } from '../../shared/repository/BrowserPrototypeRepository'
import { branchloomRepositoryKey } from '../../shared/repository/injection'
import type { BranchloomRepository } from '../../shared/domain/types'
import type { PrototypeStorage } from '../../shared/repository/storage'
import { createDemoState } from '../../shared/fixtures/demoState'
import { buildKinshipDescriptions } from '../../shared/domain/kinship'
import { buildVisibleGraph } from './model/buildVisibleGraph'
import {
  buildFamilyAwarePositions,
  buildFamilyGraphStylesheet,
  buildNetworkPositions,
  applyGraphAnnotations,
  buildCytoscapeElements,
  createNodeTapController,
  familyGraphStylesheet,
} from './composables/useFamilyGraph'
import FamilyGraph from './components/FamilyGraph.vue'
import RelationshipResearchPanel from './components/RelationshipResearchPanel.vue'
import QuickAddRelativeDialog from '../relationships/components/QuickAddRelativeDialog.vue'
import TreeView from './views/TreeView.vue'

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

async function mountTree(
  query = '',
  warningThreshold = 80,
  providedRepository?: BranchloomRepository,
) {
  const repository = providedRepository ?? new BrowserPrototypeRepository({ storage: new MemoryStorage() })
  const router = createAppRouter('memory')
  await router.push(`/project/project-demo-family/tree${query}`)
  await router.isReady()
  const fit = vi.fn()
  const relayout = vi.fn()
  const zoomIn = vi.fn()
  const zoomOut = vi.fn()
  const zoomTo = vi.fn()
  const locate = vi.fn()
  const pinia = createPinia()
  const wrapper = mount(TreeView, {
    attachTo: document.body,
    props: { warningThreshold },
    global: {
      plugins: [pinia, router],
      provide: { [branchloomRepositoryKey as symbol]: repository },
      stubs: {
        FamilyGraph: {
          name: 'FamilyGraph',
          props: [
            'graph',
            'density',
            'layoutMode',
            'displayStyle',
            'hiddenRelationKeys',
            'highlightedRelationKey',
            'selectedPersonId',
            'annotations',
          ],
          emits: ['node-click', 'node-double-click', 'canvas-click', 'selected-node-anchor-change', 'zoom-change'],
          template: `<div data-testid="family-graph">
            <button aria-label="选择林晨" @click="$emit('node-click', 'person-lin-chen'); $emit('selected-node-anchor-change', { personId: 'person-lin-chen', x1: 180, x2: 284, y1: 160, y2: 302, canvasWidth: 960, canvasHeight: 640 })">选中林晨</button>
            <button aria-label="选择陈芳" @click="$emit('node-click', 'person-chen-fang'); $emit('selected-node-anchor-change', { personId: 'person-chen-fang', x1: 360, x2: 464, y1: 160, y2: 302, canvasWidth: 960, canvasHeight: 640 })">选中陈芳</button>
            <button aria-label="设林晨为中心" @click="$emit('node-double-click', 'person-lin-chen')">设为中心</button>
            <button aria-label="点击画布空白处" @click="$emit('canvas-click')">画布空白</button>
          </div>`,
          methods: { fit, relayout, zoomIn, zoomOut, zoomTo, locate },
        },
      },
    },
  })
  wrappers.push(wrapper)
  await flushPromises()
  return { wrapper, router, repository, pinia, fit, relayout, zoomIn, zoomOut, zoomTo, locate }
}

describe('TreeView', () => {
  it('loads the default center and honors a personId jump target from the route', async () => {
    const defaults = await mountTree()
    expect(defaults.wrapper.text()).toContain('中心人物：林海')
    defaults.wrapper.unmount()
    const jumped = await mountTree('?personId=person-lin-chen')
    expect(jumped.wrapper.text()).toContain('中心人物：林晨')
  })

  it('prompts the user to configure a default center when the project has people but no default', async () => {
    const repository = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
    await repository.updateProject('project-demo-family', { defaultPersonId: undefined })

    const { wrapper } = await mountTree('', 80, repository)
    const status = wrapper.get('[role="status"]')

    expect(status.text()).toContain('尚未设置中心人物')
    expect(status.text()).toContain('请前往人物列表选择一位中心人物')
    const peopleLink = status.get('a')
    expect(peopleLink.text()).toBe('前往人物列表设置')
    expect(peopleLink.attributes('href')).toBe('/project/project-demo-family/people')
  })

  it('loads a bounded family slice instead of the project-wide relationship collection', async () => {
    const repository = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
    const getTreeFamilySlice = vi.spyOn(repository, 'getTreeFamilySlice')
    const listPeople = vi.spyOn(repository, 'listPeople')
    const listRelationships = vi.spyOn(repository, 'listRelationships')

    await mountTree('', 80, repository)

    expect(getTreeFamilySlice).toHaveBeenCalledWith('project-demo-family', 'person-lin-hai', {
      generationsUp: 2,
      generationsDown: 2,
    })
    expect(listPeople).toHaveBeenCalledWith('project-demo-family', {
      page: 1,
      pageSize: 100,
      sort: 'name',
    })
    expect(listRelationships).not.toHaveBeenCalled()
  })

  it('migrates the legacy person query to canonical personId without losing the center', async () => {
    const { wrapper, router } = await mountTree('?person=person-chen-fang')
    expect(wrapper.text()).toContain('中心人物：陈芳')
    await vi.waitFor(() => expect(router.currentRoute.value.query.personId).toBe('person-chen-fang'))
    expect(router.currentRoute.value.query.person).toBeUndefined()
  })

  it('opens preview on click and changes center on double click', async () => {
    const repository = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
    const getTreeFamilySlice = vi.spyOn(repository, 'getTreeFamilySlice')
    const { wrapper, router } = await mountTree('', 80, repository)
    await wrapper.get('button[aria-label="选择林晨"]').trigger('click')
    expect(document.body.textContent).toContain('林晨的人物预览')
    expect(document.body.textContent).toContain('添加人物')
    expect(wrapper.get('[aria-label="为林晨添加关系"]').attributes('data-placement')).toBe('right')

    await wrapper.get('button[aria-label="设林晨为中心"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('中心人物：林晨')
    expect(router.currentRoute.value.query.personId).toBe('person-lin-chen')
    expect(getTreeFamilySlice).toHaveBeenLastCalledWith('project-demo-family', 'person-lin-chen', {
      generationsUp: 2,
      generationsDown: 2,
    })
  })

  it('opens role-aware quick-add presets and dismisses them from the canvas', async () => {
    const { wrapper } = await mountTree()
    await wrapper.get('button[aria-label="选择林晨"]').trigger('click')

    const quickAdd = wrapper.getComponent(QuickAddRelativeDialog)
    await wrapper.get('button[aria-label="为林晨添加父母"]').trigger('click')
    expect(quickAdd.props()).toMatchObject({ open: true, preset: 'parent' })
    expect(document.body.textContent).toContain('为林晨添加父母')
    expect((document.querySelector('select[name="category"]') as HTMLSelectElement).value).toBe('parent')
    expect((document.querySelector('select[name="direction"]') as HTMLSelectElement).value).toBe('relative-is-parent')

    quickAdd.vm.$emit('close')
    await wrapper.vm.$nextTick()
    await wrapper.get('button[aria-label="为林晨添加伴侣"]').trigger('click')
    expect(quickAdd.props()).toMatchObject({ open: true, preset: 'partner' })
    expect(document.body.textContent).toContain('为林晨添加伴侣')
    expect((document.querySelector('select[name="category"]') as HTMLSelectElement).value).toBe('partner')

    quickAdd.vm.$emit('close')
    await wrapper.vm.$nextTick()
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await wrapper.vm.$nextTick()
    expect(wrapper.find('[aria-label="为林晨添加关系"]').exists()).toBe(false)

    await wrapper.get('button[aria-label="选择林晨"]').trigger('click')
    await wrapper.get('button[aria-label="点击画布空白处"]').trigger('click')
    expect(wrapper.find('[aria-label="为林晨添加关系"]').exists()).toBe(false)
    expect(wrapper.find('article.person-preview').exists()).toBe(false)
  })

  it('opens the selected person edit page from the preview header', async () => {
    const { wrapper, router } = await mountTree()
    await wrapper.get('button[aria-label="选择林晨"]').trigger('click')

    const editLink = wrapper.get('a[aria-label="编辑人物：林晨"]')
    await editLink.trigger('click')
    await vi.waitFor(() => expect(router.currentRoute.value.name).toBe('person-edit'))

    expect(router.currentRoute.value.params).toMatchObject({
      projectId: 'project-demo-family',
      personId: 'person-lin-chen',
    })
    expect(router.currentRoute.value.query.returnTo)
      .toBe('/project/project-demo-family/tree?previewPersonId=person-lin-chen')
  })

  it('opens the selected person detail page from the preview header', async () => {
    const { wrapper, router } = await mountTree()
    await wrapper.get('button[aria-label="选择林晨"]').trigger('click')

    expect(wrapper.get('article.person-preview').text()).toContain('亲生父亲')
    expect(wrapper.get('article.person-preview').text()).toContain('亲生母亲')
    await wrapper.get('a[aria-label="查看人物详情：林晨"]').trigger('click')
    await vi.waitFor(() => expect(router.currentRoute.value.name).toBe('person-detail'))

    expect(router.currentRoute.value.params).toMatchObject({
      projectId: 'project-demo-family',
      personId: 'person-lin-chen',
    })
  })

  it('restores the person preview from the tree route and clears it when closed', async () => {
    const { wrapper, router } = await mountTree(
      '?personId=person-lin-hai&previewPersonId=person-lin-chen',
    )

    expect(wrapper.get('a[aria-label="编辑人物：林晨"]')).toBeTruthy()
    await wrapper.get('button[aria-label="关闭人物预览"]').trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.query.previewPersonId).toBeUndefined()
    expect(wrapper.find('a[aria-label="编辑人物：林晨"]').exists()).toBe(false)
  })

  it('uses the selected person as center when switching to ancestor or descendant mode', async () => {
    const repository = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
    const getTreeFamilySlice = vi.spyOn(repository, 'getTreeFamilySlice')
    const { wrapper, router } = await mountTree('', 80, repository)

    await wrapper.get('button[aria-label="选择林晨"]').trigger('click')
    await wrapper.get('select[name="treeMode"]').setValue('ancestors')
    await flushPromises()

    expect(wrapper.text()).toContain('中心人物：林晨')
    expect(router.currentRoute.value.query.personId).toBe('person-lin-chen')
    expect(getTreeFamilySlice).toHaveBeenLastCalledWith('project-demo-family', 'person-lin-chen', {
      generationsUp: 2,
      generationsDown: 0,
    })

    await wrapper.get('button[aria-label="选择陈芳"]').trigger('click')
    await wrapper.get('select[name="treeMode"]').setValue('descendants')
    await flushPromises()

    expect(wrapper.text()).toContain('中心人物：陈芳')
    expect(router.currentRoute.value.query.personId).toBe('person-chen-fang')
    expect(getTreeFamilySlice).toHaveBeenLastCalledWith('project-demo-family', 'person-chen-fang', {
      generationsUp: 0,
      generationsDown: 2,
    })
  })

  it('consumes a relationship locator when the user chooses a new center', async () => {
    const repository = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
    const getRelationship = vi.spyOn(repository, 'getRelationship')
    const listRelationships = vi.spyOn(repository, 'listRelationships')
    const { wrapper, router } = await mountTree('?relationshipId=relationship-guoqiang-hai', 80, repository)
    expect(wrapper.text()).toContain('已定位关系')
    expect(getRelationship).toHaveBeenCalledWith('project-demo-family', 'relationship-guoqiang-hai')
    expect(listRelationships).not.toHaveBeenCalled()

    await wrapper.get('button[aria-label="设林晨为中心"]').trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.query.relationshipId).toBeUndefined()
    expect(router.currentRoute.value.query.relationship).toBeUndefined()
    expect(wrapper.text()).not.toContain('已定位关系')
  })

  it('searches the repository for jump targets outside the initial directory page', async () => {
    const base = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
    const distant = {
      ...(await base.getPerson('person-lin-hai')),
      id: 'person-distant',
      names: [{ value: '远房人物', type: 'personal', primary: true as const }],
    }
    const listPeople = vi.fn(async (projectId: string, query: Parameters<BranchloomRepository['listPeople']>[1]) => {
      if (query.search === '远房') {
        return { items: [distant], total: 1, page: 1, pageSize: query.pageSize }
      }
      return base.listPeople(projectId, query)
    }) as BranchloomRepository['listPeople']
    const repository = new Proxy(base, {
      get(target, property) {
        if (property === 'listPeople') return listPeople
        const value = Reflect.get(target, property, target) as unknown
        return typeof value === 'function' ? value.bind(target) : value
      },
    }) as BranchloomRepository

    const { wrapper } = await mountTree('', 80, repository)
    await wrapper.get('input[aria-label="搜索跳转人物"]').setValue('远房')
    await flushPromises()

    expect(listPeople).toHaveBeenLastCalledWith('project-demo-family', {
      page: 1,
      pageSize: 100,
      search: '远房',
      sort: 'name',
    })
    expect(wrapper.get('select[name="personJump"]').text()).toContain('远房人物')
    expect(wrapper.get('[aria-label="定位远房人物"]').isVisible()).toBe(true)
  })

  it('puts an exact name before biography mentions and locates that person with Enter', async () => {
    const { wrapper, locate } = await mountTree()
    const search = wrapper.get('input[aria-label="搜索跳转人物"]')
    await search.setValue('赵雯')
    await flushPromises()

    const results = wrapper.get('[aria-label="人物搜索结果"]').findAll('li button')
    expect(results.map((button) => button.attributes('aria-label'))).toEqual(['定位赵雯', '定位林晨'])
    await search.trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(locate).toHaveBeenCalledWith('person-zhao-wen')
    expect(wrapper.getComponent({ name: 'FamilyGraph' }).props('selectedPersonId')).toBe('person-zhao-wen')
  })

  it('shows partial-name matches, highlights them without resetting the graph, and locates the result', async () => {
    const { wrapper, router, locate } = await mountTree()
    const canvas = wrapper.getComponent({ name: 'FamilyGraph' })
    const originalGraph = canvas.props('graph')
    await wrapper.get('input[aria-label="搜索跳转人物"]').setValue(' 梅兰 ')
    await flushPromises()
    expect(wrapper.get('[aria-label="人物搜索结果"]').text()).toContain('找到 1 位人物')
    expect(wrapper.get('[aria-label="定位王梅兰"]').isVisible()).toBe(true)
    expect(canvas.props('annotations').searchPersonIds.has('person-wang-meilan')).toBe(true)
    expect(canvas.props('graph')).toBe(originalGraph)

    await wrapper.get('[aria-label="定位王梅兰"]').trigger('click')
    await flushPromises()
    expect(canvas.props('selectedPersonId')).toBe('person-wang-meilan')
    expect(locate).toHaveBeenCalledWith('person-wang-meilan')
    if (!originalGraph.nodes.some(({ id }: { id: string }) => id === 'person-wang-meilan')) {
      expect(router.currentRoute.value.query.personId).toBe('person-wang-meilan')
    }
    await wrapper.get('input[aria-label="搜索跳转人物"]').setValue('')
    await flushPromises()
    expect(canvas.props('annotations').searchPersonIds.size).toBe(0)
    expect(wrapper.find('[aria-label="人物搜索结果"]').exists()).toBe(false)
  })

  it('locates an existing visible match with Enter and retains the current center', async () => {
    const { wrapper, router, locate } = await mountTree()
    const search = wrapper.get('input[aria-label="搜索跳转人物"]')
    await search.setValue('晨晨')
    await flushPromises()
    await search.trigger('keydown', { key: 'Enter' })
    await flushPromises()
    expect(locate).toHaveBeenCalledWith('person-lin-chen')
    expect(wrapper.text()).toContain('中心人物：林海')
    expect(router.currentRoute.value.query.personId).toBeUndefined()
  })

  it('waits for an off-screen search target’s new family slice before locating it', async () => {
    const { wrapper, repository, locate } = await mountTree()
    await wrapper.get('select[name="treeMode"]').setValue('ancestors')
    await wrapper.get('input[name="generationsUp"]').setValue('0')
    await flushPromises()
    const graph = wrapper.getComponent({ name: 'FamilyGraph' })
    expect(graph.props('graph').nodes.some(({ id }: { id: string }) => id === 'person-wang-meilan')).toBe(false)
    const slice = await repository.getTreeFamilySlice('project-demo-family', 'person-wang-meilan', { generationsUp: 0, generationsDown: 0 })
    let finishSlice!: (value: typeof slice) => void
    vi.spyOn(repository, 'getTreeFamilySlice').mockReturnValueOnce(new Promise((resolve) => { finishSlice = resolve }))
    await wrapper.get('input[aria-label="搜索跳转人物"]').setValue('梅兰')
    await flushPromises()
    await wrapper.get('[aria-label="定位王梅兰"]').trigger('click')
    await flushPromises()
    expect(locate).not.toHaveBeenCalled()
    finishSlice(slice)
    await flushPromises()
    expect(locate).toHaveBeenCalledOnce()
    expect(locate).toHaveBeenCalledWith('person-wang-meilan')
    expect(graph.props('selectedPersonId')).toBe('person-wang-meilan')
  })

  it('keeps the graph available while search fails, allows retry, and reports empty results', async () => {
    const { wrapper, repository } = await mountTree()
    const listPeople = vi.spyOn(repository, 'listPeople').mockRejectedValueOnce(new Error('搜索暂时不可用'))
    const search = wrapper.get('input[aria-label="搜索跳转人物"]')
    await search.setValue('梅兰')
    await flushPromises()
    expect(wrapper.get('[aria-label="人物搜索结果"]').text()).toContain('搜索暂时不可用')
    expect(wrapper.find('[data-testid="family-graph"]').exists()).toBe(true)
    await wrapper.get('[aria-label="人物搜索结果"] button').trigger('click')
    await flushPromises()
    expect(wrapper.find('[aria-label="定位王梅兰"]').exists()).toBe(true)
    expect(listPeople).toHaveBeenCalledTimes(2)
    await search.setValue('不存在的测试人物')
    await flushPromises()
    expect(wrapper.get('[aria-label="人物搜索结果"]').text()).toContain('未找到匹配人物')
    await search.trigger('keydown', { key: 'Escape' })
    expect(wrapper.find('[aria-label="人物搜索结果"]').exists()).toBe(false)
  })

  it('ignores stale search responses instead of replacing the newest matches', async () => {
    const { wrapper, repository } = await mountTree()
    const originalList = repository.listPeople.bind(repository)
    let finishOldSearch!: (value: Awaited<ReturnType<typeof originalList>>) => void
    vi.spyOn(repository, 'listPeople').mockImplementation((projectId, query) => query.search === '梅'
      ? new Promise((resolve) => { finishOldSearch = resolve }) : originalList(projectId, query))
    const search = wrapper.get('input[aria-label="搜索跳转人物"]')
    await search.setValue('梅')
    expect(wrapper.get('[aria-label="人物搜索结果"]').text()).toContain('正在搜索')
    await search.setValue('林晨')
    await flushPromises()
    finishOldSearch(await originalList('project-demo-family', { search: '梅', page: 1, pageSize: 100, sort: 'name' }))
    await flushPromises()
    expect(wrapper.find('[aria-label="定位林晨"]').exists()).toBe(true)
    expect(wrapper.find('[aria-label="定位王梅兰"]').exists()).toBe(false)
  })

  it('shows the selected person’s kinship terms and clears them on deselection', async () => {
    const { wrapper } = await mountTree()
    await wrapper.get('[aria-label="选择林晨"]').trigger('click')
    const canvas = wrapper.getComponent({ name: 'FamilyGraph' })
    expect(canvas.props('annotations').kinships.get('person-lin-hai')?.label).toBe('爸爸')
    expect(canvas.props('annotations').kinships.get('person-chen-fang')?.label).toBe('妈妈')
    expect(canvas.props('annotations').kinships.get('person-lin-guoqiang')?.label).toBe('爷爷')
    await wrapper.get('[aria-label="点击画布空白处"]').trigger('click')
    expect(canvas.props('annotations').kinships.size).toBe(0)
  })

  it('controls mode, generations, density, collapse, fit and relayout accessibly', async () => {
    const repository = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
    const getTreeFamilySlice = vi.spyOn(repository, 'getTreeFamilySlice')
    const { wrapper, fit, relayout, zoomIn, zoomOut, zoomTo } = await mountTree('', 80, repository)
    await wrapper.get('select[name="treeMode"]').setValue('combined')
    await wrapper.get('input[name="generationsUp"]').setValue('1')
    await wrapper.get('input[name="generationsDown"]').setValue('8')
    await flushPromises()
    expect(getTreeFamilySlice).toHaveBeenLastCalledWith('project-demo-family', 'person-lin-hai', {
      generationsUp: 1,
      generationsDown: 8,
    })
    await wrapper.get('input[name="showDates"]').setValue(false)
    await wrapper.get('input[name="showNames"]').setValue(true)
    await wrapper.get('button[aria-label="选择林晨"]').trigger('click')
    document.querySelector<HTMLButtonElement>('button[name="收起林晨分支"]')!.click()
    await flushPromises()
    ;(wrapper.vm as unknown as { fitCanvas(): void }).fitCanvas()
    await wrapper.get('button[name="重新布局"]').trigger('click')
    await wrapper.get('button[aria-label="放大"]').trigger('click')
    wrapper.getComponent({ name: 'FamilyGraph' }).vm.$emit('zoomChange', 1.2)
    await wrapper.get('button[aria-label="缩小"]').trigger('click')
    await wrapper.get('input[aria-label="缩放百分比"]').setValue('125')
    wrapper.getComponent({ name: 'FamilyGraph' }).vm.$emit('zoomChange', 1.25)
    await wrapper.vm.$nextTick()
    expect(wrapper.text()).toContain('已收起 1 个分支')
    expect(wrapper.getComponent({ name: 'FamilyGraph' }).props('density')).toMatchObject({
      dates: false,
      names: true,
    })
    expect(fit).toHaveBeenCalledOnce()
    expect(relayout).toHaveBeenCalledOnce()
    expect(zoomIn).toHaveBeenCalledOnce()
    expect(zoomOut).toHaveBeenCalledOnce()
    expect(zoomTo).toHaveBeenCalledWith(1.25)
    expect((wrapper.get('input[aria-label="缩放百分比"]').element as HTMLInputElement).value).toBe('125')
  })

  it('opens the Task9 quick-add dialog from the selected person and refreshes after save', async () => {
    const { wrapper, repository } = await mountTree()
    await wrapper.get('button[aria-label="选择林晨"]').trigger('click')
    document.querySelector<HTMLButtonElement>('button[name="添加人物"]')!.click()
    await flushPromises()
    expect(document.body.textContent).toContain('创建一个新人物，并设置其与当前人物的关系。')
    expect(wrapper.getComponent(QuickAddRelativeDialog).props('open')).toBe(true)
    const input = document.querySelector<HTMLInputElement>('#quick-relative-name')!
    input.value = '林小满'
    input.dispatchEvent(new Event('input', { bubbles: true }))
    const relationshipType = document.querySelector<HTMLSelectElement>('select[name="relationshipType"]')!
    relationshipType.value = 'biological'
    relationshipType.dispatchEvent(new Event('change', { bubbles: true }))
    document.querySelector<HTMLButtonElement>('button[name="添加并关联"]')!.click()
    await flushPromises()
    const saved = await repository.listPeople('project-demo-family', {
      search: '林小满', page: 1, pageSize: 10, sort: 'name',
    })
    expect(saved.items).toHaveLength(1)
    expect(wrapper.getComponent(QuickAddRelativeDialog).props('open')).toBe(false)
    expect(wrapper.getComponent({ name: 'FamilyGraph' }).props('graph').nodes)
      .toContainEqual(expect.objectContaining({ primaryName: '林小满' }))
  })

  it('opens the full-page person creator from the exposed topbar action', async () => {
    const { wrapper, router } = await mountTree()
    const push = vi.spyOn(router, 'push')

    ;(wrapper.vm as unknown as { addPerson(): void }).addPerson()

    expect(push).toHaveBeenCalledWith({
      name: 'person-new',
      params: { projectId: 'project-demo-family' },
    })
  })

  it('keeps a child quick-added from a direct partner visible in the refreshed graph', async () => {
    const { wrapper } = await mountTree()
    await wrapper.get('button[aria-label="选择陈芳"]').trigger('click')
    await wrapper.get('button[aria-label="为陈芳添加子女"]').trigger('click')
    await flushPromises()
    const input = document.querySelector<HTMLInputElement>('#quick-relative-name')!
    input.value = '陈小禾'
    input.dispatchEvent(new Event('input', { bubbles: true }))
    const relationshipType = document.querySelector<HTMLSelectElement>('select[name="relationshipType"]')!
    relationshipType.value = 'biological'
    relationshipType.dispatchEvent(new Event('change', { bubbles: true }))
    const direction = document.querySelector<HTMLSelectElement>('select[name="direction"]')!
    expect(direction.value).toBe('current-is-parent')
    const additionalParent = document.querySelector<HTMLSelectElement>('select[name="additionalParentId"]')!
    additionalParent.value = '__current-parent-only__'
    additionalParent.dispatchEvent(new Event('change', { bubbles: true }))
    await flushPromises()
    document.querySelector<HTMLButtonElement>('button[name="添加并关联"]')!.click()
    await flushPromises()

    expect(wrapper.getComponent({ name: 'FamilyGraph' }).props('graph').nodes)
      .toContainEqual(expect.objectContaining({ primaryName: '陈小禾', generation: 1 }))
  })

  it('immediately renders both parents after adding a child from the mother', async () => {
    const { wrapper } = await mountTree()
    await wrapper.get('button[aria-label="选择陈芳"]').trigger('click')
    await wrapper.get('button[aria-label="为陈芳添加子女"]').trigger('click')
    await flushPromises()
    const dialog = new DOMWrapper(document.querySelector<HTMLFormElement>('form.quick-relative')!)
    await dialog.get('input[name="relativeName"]').setValue('双亲连线子女')
    await dialog.get('select[name="relationshipType"]').setValue('biological')
    await dialog.get('select[name="additionalParentId"]').setValue('person-lin-hai')
    await dialog.get('select[name="additionalParentType"]').setValue('biological')
    await dialog.get('button[name="添加并关联"]').trigger('click')
    await flushPromises()

    const graph = wrapper.getComponent({ name: 'FamilyGraph' }).props('graph')
    const child = graph.nodes.find((node: { primaryName: string }) => node.primaryName === '双亲连线子女')
    expect(child).toBeDefined()
    expect(graph.edges.filter((edge: { target: string }) => edge.target === child.id).map((edge: { source: string }) => edge.source).sort())
      .toEqual(['person-chen-fang', 'person-lin-hai'])
    const rendered = buildCytoscapeElements(graph, { avatars: false, dates: false, places: false, relationships: true })
    const childEdge = rendered.find(({ data }) => data?.familyRole === 'child' && data?.target === child.id)
    expect(childEdge).toBeDefined()
    expect(rendered.filter(({ data }) => data?.familyRole === 'parent' && data?.familyId === childEdge!.data!.familyId)
      .map(({ data }) => data?.source).sort()).toEqual(['person-chen-fang', 'person-lin-hai'])
  })

  it('shows accessible loading, error, missing-center, and threshold warning states', async () => {
    const missing = await mountTree('?personId=missing')
    expect(missing.wrapper.get('[role="status"]').text()).toContain('没有找到中心人物')

    missing.wrapper.unmount()
    const threshold = await mountTree('', 2)
    expect(threshold.wrapper.get('[role="alert"]').text()).toContain('缩小显示范围')

    threshold.wrapper.unmount()
    const base = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
    const failing = new Proxy(base, {
      get(target, property) {
        if (property === 'getTreeFamilySlice') return vi.fn().mockRejectedValue(new Error('关系索引损坏'))
        const value = Reflect.get(target, property, target) as unknown
        return typeof value === 'function' ? value.bind(target) : value
      },
    }) as BranchloomRepository
    const errored = await mountTree('', 80, failing)
    expect(errored.wrapper.get('[role="alert"]').text()).toContain('关系索引损坏')
  })

  it('renders a collapsible dynamic legend listing only currently visible edge types', async () => {
    const { wrapper } = await mountTree()
    const legendElement = wrapper.get('[aria-label="关系图例"]')
    const items = legendElement.findAll('.tree-view__legend-list li')
    const labels = items.map((item) => item.text())
    const visibleEdgeLabels = new Set(
      wrapper.getComponent({ name: 'FamilyGraph' }).props('graph').edges.map((edge: { label: string }) => edge.label),
    )
    expect(new Set(labels)).toEqual(visibleEdgeLabels)
    expect(labels).toContain('亲生')
    expect(labels).toContain('婚姻')
    expect(labels).not.toContain('订婚')
    expect(labels).not.toContain('分居')
    expect(legendElement.find('svg').attributes('aria-hidden')).toBe('true')

    const toggle = legendElement.get('button[aria-label="收起图例"]')
    expect(toggle.attributes('aria-expanded')).toBe('true')
    await toggle.trigger('click')
    expect(legendElement.find('.tree-view__legend-list').exists()).toBe(false)
    expect(legendElement.get('button[aria-label="展开图例"]').attributes('aria-expanded')).toBe('false')
  })

  it('toggles association overlay, filters by custom relation type, updates legend, and switches canvas layout', async () => {
    const repository = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
    const mentorType = await repository.saveRelationType({
      id: 'rt-tree-mentor',
      projectId: 'project-demo-family',
      topology: 'association',
      name: '师徒',
      direction: 'directed',
      fromRole: '师父',
      toRole: '徒弟',
      lineStyle: 'dash_dot',
      colorToken: 'amber',
      description: '',
      sortOrder: 10,
      createdAt: '2026-11-23T00:00:00.000Z',
      updatedAt: '2026-11-23T00:00:00.000Z',
    })
    const rivalType = await repository.saveRelationType({
      id: 'rt-tree-rival',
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
    })
    await repository.saveRelationship({
      id: 'rel-tree-mentor',
      projectId: 'project-demo-family',
      category: 'association',
      type: 'custom',
      relationTypeId: mentorType.id,
      fromPersonId: 'person-lin-hai',
      toPersonId: 'person-lin-chen',
      notes: '',
      sourceIds: [],
    })
    await repository.saveRelationship({
      id: 'rel-tree-rival',
      projectId: 'project-demo-family',
      category: 'association',
      type: 'custom',
      relationTypeId: rivalType.id,
      fromPersonId: 'person-lin-hai',
      toPersonId: 'person-chen-fang',
      notes: '',
      sourceIds: [],
    })

    const { wrapper } = await mountTree('', 80, repository)
    const canvas = wrapper.getComponent({ name: 'FamilyGraph' })
    expect(canvas.props('layoutMode')).toBe('tree')
    expect(wrapper.get('[aria-label="关系图例"]').text()).toContain('师徒')
    expect(wrapper.get('[aria-label="关系图例"]').text()).toContain('宿敌')
    expect(wrapper.find('[data-legend-key="custom:rt-tree-mentor"] polygon').exists()).toBe(true)
    expect(wrapper.find('[data-legend-key="custom:rt-tree-rival"] polygon').exists()).toBe(false)

    // Filter to a specific association type
    await wrapper.get('select[name="associationTypeFilter"]').setValue(mentorType.id)
    expect(wrapper.get('[aria-label="关系图例"]').text()).toContain('师徒')
    expect(wrapper.get('[aria-label="关系图例"]').text()).not.toContain('宿敌')

    // Hide association layer completely
    await wrapper.get('button[name="toggleAssociations"]').trigger('click')
    expect(wrapper.get('[aria-label="关系图例"]').text()).not.toContain('师徒')
    expect(canvas.props('graph').edges.some((edge: { category: string }) => edge.category === 'association')).toBe(false)

    // Switch layout to network
    await wrapper.get('button[data-layout="network"]').trigger('click')
    expect(canvas.props('layoutMode')).toBe('network')
    expect(wrapper.get('button[data-layout="network"]').attributes('aria-pressed')).toBe('true')
  })

  it('displays custom relation label, role sentence, certainty, and tradition in RelationshipResearchPanel', async () => {
    const router = createAppRouter('memory')
    await router.push('/project/project-demo-family/tree')
    await router.isReady()
    const state = createDemoState()
    const wrapper = mount(RelationshipResearchPanel, {
      global: { plugins: [createPinia(), router] },
      props: {
        projectId: 'project-demo-family',
        relationship: {
          id: 'rel-custom-research',
          projectId: 'project-demo-family',
          category: 'association',
          type: 'custom',
          relationTypeId: 'rt-research-mentor',
          fromPersonId: 'person-lin-hai',
          toPersonId: 'person-lin-chen',
          certainty: 'legendary',
          tradition: '族谱口传',
          notes: '授业关系',
          sourceIds: [],
        },
        people: state.people,
        places: state.places,
        sources: state.sources,
        citations: state.citations,
        relationTypes: [{
          id: 'rt-research-mentor',
          projectId: 'project-demo-family',
          topology: 'association',
          name: '师徒',
          direction: 'directed',
          fromRole: '师父',
          toRole: '徒弟',
          lineStyle: 'dash_dot',
          colorToken: 'amber',
          description: '',
          sortOrder: 10,
          createdAt: '2026-11-23T00:00:00.000Z',
          updatedAt: '2026-11-23T00:00:00.000Z',
        }],
      },
    })
    wrappers.push(wrapper)
    expect(wrapper.text()).toContain('师徒')
    expect(wrapper.text()).toContain('林海（师父） → 林晨（徒弟）')
    expect(wrapper.text()).toContain('传说／异说')
    expect(wrapper.text()).toContain('族谱口传')
  })

  it('falls back to default atelier/auto displayStyle when project omits displayStyle', async () => {
    const repository = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
    const project = await repository.getProject('project-demo-family')
    expect(project.displayStyle).toBeUndefined()

    const { wrapper, pinia } = await mountTree('', 80, repository)
    const canvas = wrapper.getComponent({ name: 'FamilyGraph' })
    expect(canvas.props('displayStyle')).toEqual({ theme: 'atelier', edgeRouting: 'auto' })
    expect(wrapper.get('[data-theme-option="atelier"]').attributes('aria-pressed')).toBe('true')
    expect(wrapper.get('[data-routing-option="auto"]').attributes('aria-pressed')).toBe('true')
    const session = useSessionStore(pinia)
    expect(session.currentProject?.id).toBe('project-demo-family')
  })

  it('switches theme and mix-and-match edge routing, persists via repository, and rolls back on failure', async () => {
    const repository = new BrowserPrototypeRepository({ storage: new MemoryStorage() })
    const updateProject = vi.spyOn(repository, 'updateProject')
    const { wrapper, pinia } = await mountTree('', 80, repository)
    const session = useSessionStore(pinia)
    const notifications = useNotificationsStore(pinia)
    const canvas = wrapper.getComponent({ name: 'FamilyGraph' })

    await wrapper.get('summary[aria-label="画布与界面风格"]').trigger('click')
    await wrapper.get('[data-theme-option="studio"]').trigger('click')
    await flushPromises()

    expect(updateProject).toHaveBeenLastCalledWith('project-demo-family', {
      displayStyle: { theme: 'studio', edgeRouting: 'auto' },
    })
    expect(canvas.props('displayStyle')).toEqual({ theme: 'studio', edgeRouting: 'auto' })
    expect(session.currentProject?.displayStyle).toEqual({ theme: 'studio', edgeRouting: 'auto' })

    // Mix and match studio theme with orthogonal routing
    await wrapper.get('[data-routing-option="orthogonal"]').trigger('click')
    await flushPromises()

    expect(updateProject).toHaveBeenLastCalledWith('project-demo-family', {
      displayStyle: { theme: 'studio', edgeRouting: 'orthogonal' },
    })
    expect(canvas.props('displayStyle')).toEqual({ theme: 'studio', edgeRouting: 'orthogonal' })
    expect(session.currentProject?.displayStyle).toEqual({ theme: 'studio', edgeRouting: 'orthogonal' })

    // Switch to obsidian + bezier and verify reload persistence
    await wrapper.get('[data-theme-option="obsidian"]').trigger('click')
    await flushPromises()
    await wrapper.get('[data-routing-option="bezier"]').trigger('click')
    await flushPromises()

    wrapper.unmount()
    const reloaded = await mountTree('', 80, repository)
    expect(reloaded.wrapper.getComponent({ name: 'FamilyGraph' }).props('displayStyle')).toEqual({
      theme: 'obsidian',
      edgeRouting: 'bezier',
    })

    // Failure rollback check
    const reloadedSession = useSessionStore(reloaded.pinia)
    const reloadedNotifications = useNotificationsStore(reloaded.pinia)
    vi.spyOn(repository, 'updateProject').mockRejectedValueOnce(new Error('风格保存失败'))
    await reloaded.wrapper.get('[data-theme-option="atelier"]').trigger('click')
    await flushPromises()

    expect(reloaded.wrapper.getComponent({ name: 'FamilyGraph' }).props('displayStyle')).toEqual({
      theme: 'obsidian',
      edgeRouting: 'bezier',
    })
    expect(reloadedSession.currentProject?.displayStyle).toEqual({
      theme: 'obsidian',
      edgeRouting: 'bezier',
    })
    expect(reloadedNotifications.notifications.at(-1)?.tone).toBe('danger')
  })

  it('filters and highlights relation types interactively from the floating legend', async () => {
    const { wrapper } = await mountTree()
    const canvas = wrapper.getComponent({ name: 'FamilyGraph' })
    const bioButton = wrapper.get('[data-legend-key="builtin:biological"] button.tree-view__legend-item')
    const marriedButton = wrapper.get('[data-legend-key="builtin:married"] button.tree-view__legend-item')

    expect(bioButton.attributes('aria-pressed')).toBe('true')
    expect((canvas.props('hiddenRelationKeys') as ReadonlySet<string>).size).toBe(0)

    await bioButton.trigger('click')
    expect(bioButton.attributes('aria-pressed')).toBe('false')
    expect(bioButton.classes()).toContain('is-hidden')
    expect((canvas.props('hiddenRelationKeys') as ReadonlySet<string>).has('builtin:biological')).toBe(true)

    await marriedButton.trigger('mouseenter')
    expect(canvas.props('highlightedRelationKey')).toBe('builtin:married')
    expect(marriedButton.classes()).toContain('is-highlighted')

    await marriedButton.trigger('mouseleave')
    expect(canvas.props('highlightedRelationKey')).toBe('')

    await wrapper.get('button[aria-label="重置图例筛选"]').trigger('click')
    expect(bioButton.attributes('aria-pressed')).toBe('true')
    expect(bioButton.classes()).not.toContain('is-hidden')
    expect((canvas.props('hiddenRelationKeys') as ReadonlySet<string>).size).toBe(0)
  })
})

describe('FamilyGraph lifecycle', () => {
  it('destroys a late async graph runtime and never updates after unmount', async () => {
    const runtime = { destroy: vi.fn(), update: vi.fn(), fit: vi.fn(), relayout: vi.fn() }
    let resolveRuntime!: (value: typeof runtime) => void
    const create = vi.fn(() => new Promise<typeof runtime>((resolve) => { resolveRuntime = resolve }))
    const wrapper = mount(FamilyGraph, {
      props: {
        graph: { status: 'ready', nodes: [], edges: [], thresholdExceeded: false, warningThreshold: 80 },
        density: { avatars: true, dates: true, places: true, relationships: true },
        adapter: { create },
      },
    })
    wrapper.unmount()
    resolveRuntime(runtime)
    await flushPromises()
    expect(runtime.destroy).toHaveBeenCalledOnce()
    expect(runtime.update).not.toHaveBeenCalled()
  })

  it('wires graph callbacks, updates a live runtime, and destroys it on unmount', async () => {
    const runtime = { destroy: vi.fn(), update: vi.fn(), focus: vi.fn(), annotate: vi.fn(), locate: vi.fn(), fit: vi.fn(), relayout: vi.fn() }
    const create = vi.fn().mockResolvedValue(runtime)
    const graph = buildVisibleGraph(createDemoState(), {
      centerPersonId: 'person-lin-hai', mode: 'combined', generationsUp: 2, generationsDown: 2,
      collapsedPersonIds: new Set(),
    })
    const wrapper = mount(FamilyGraph, {
      props: {
        graph,
        selectedPersonId: '',
        density: { avatars: true, dates: true, places: true, relationships: true },
        adapter: { create },
      },
    })
    await flushPromises()
    const callbacks = create.mock.calls[0]![0]
    const anchor = {
      personId: 'person-lin-chen', x1: 10, x2: 114, y1: 20, y2: 162,
      canvasWidth: 800, canvasHeight: 600,
    }
    callbacks.onNodeClick('person-lin-chen')
    callbacks.onNodeDoubleClick('person-lin-chen')
    callbacks.onCanvasClick()
    callbacks.onSelectedNodeAnchorChange(anchor)
    callbacks.onZoomChange(1.25)
    expect(wrapper.emitted('nodeClick')).toEqual([['person-lin-chen']])
    expect(wrapper.emitted('nodeDoubleClick')).toEqual([['person-lin-chen']])
    expect(wrapper.emitted('canvasClick')).toEqual([[]])
    expect(wrapper.emitted('selectedNodeAnchorChange')).toEqual([[anchor]])
    expect(wrapper.emitted('zoomChange')).toEqual([[1.25]])

    await wrapper.setProps({ density: { avatars: false, dates: true, places: true, relationships: true } })
    expect(runtime.update).toHaveBeenCalled()
    await wrapper.setProps({ selectedPersonId: 'person-lin-chen' })
    expect(runtime.focus).toHaveBeenLastCalledWith('person-lin-chen')
    const state = createDemoState()
    const annotations = {
      searchPersonIds: new Set(['person-lin-hai']),
      kinships: buildKinshipDescriptions(state.people, state.relationships, 'person-lin-chen'),
    }
    runtime.update.mockClear()
    await wrapper.setProps({ annotations })
    expect(runtime.annotate).toHaveBeenLastCalledWith(annotations)
    expect(runtime.update).not.toHaveBeenCalled()
    expect(wrapper.get('[role="status"]').text()).toBe('林晨对其他人物的称呼')
    expect(wrapper.find('details').exists()).toBe(false)
    expect(wrapper.find('button').exists()).toBe(false)
    wrapper.vm.locate('person-lin-hai')
    expect(runtime.locate).toHaveBeenLastCalledWith('person-lin-hai')
    wrapper.unmount()
    expect(runtime.destroy).toHaveBeenCalledOnce()
  })

  it('applies the latest graph and density after an async adapter finishes creating', async () => {
    const runtime = { destroy: vi.fn(), update: vi.fn(), annotate: vi.fn(), locate: vi.fn(), fit: vi.fn(), relayout: vi.fn() }
    let resolveRuntime!: (value: typeof runtime) => void
    const create = vi.fn(() => new Promise<typeof runtime>((resolve) => { resolveRuntime = resolve }))
    const first = buildVisibleGraph(createDemoState(), {
      centerPersonId: 'person-lin-hai', mode: 'ancestors', generationsUp: 1, generationsDown: 0,
      collapsedPersonIds: new Set(),
    })
    const latest = buildVisibleGraph(createDemoState(), {
      centerPersonId: 'person-lin-chen', mode: 'descendants', generationsUp: 0, generationsDown: 1,
      collapsedPersonIds: new Set(),
    })
    const latestDensity = { avatars: false, dates: false, places: true, relationships: false }
    const wrapper = mount(FamilyGraph, {
      props: {
        graph: first,
        density: { avatars: true, dates: true, places: true, relationships: true },
        adapter: { create },
      },
    })
    const latestAnnotations = { searchPersonIds: new Set(['person-lin-chen']), kinships: new Map() }
    await wrapper.setProps({ graph: latest, density: latestDensity, annotations: latestAnnotations })
    wrapper.vm.locate('person-lin-chen')
    expect(runtime.update).not.toHaveBeenCalled()
    resolveRuntime(runtime)
    await flushPromises()
    expect(runtime.update).toHaveBeenCalledWith(latest, latestDensity)
    expect(runtime.annotate).toHaveBeenLastCalledWith(latestAnnotations)
    expect(runtime.locate).toHaveBeenLastCalledWith('person-lin-chen')
    wrapper.unmount()
  })

  it('destroys a live runtime exactly once and shows an error when update throws', async () => {
    const runtime = {
      destroy: vi.fn(),
      update: vi.fn().mockImplementationOnce(() => undefined).mockImplementation(() => { throw new Error('布局更新失败') }),
      fit: vi.fn(), relayout: vi.fn(),
    }
    const graph = buildVisibleGraph(createDemoState(), {
      centerPersonId: 'person-lin-hai', mode: 'combined', generationsUp: 2, generationsDown: 2,
      collapsedPersonIds: new Set(),
    })
    const wrapper = mount(FamilyGraph, {
      props: {
        graph, density: { avatars: true, dates: true, places: true, relationships: true },
        adapter: { create: vi.fn().mockResolvedValue(runtime) },
      },
    })
    await flushPromises()
    await wrapper.setProps({ density: { avatars: false, dates: true, places: true, relationships: true } })
    expect(wrapper.get('[role="alert"]').text()).toContain('布局更新失败')
    expect(runtime.destroy).toHaveBeenCalledOnce()
    await wrapper.setProps({ density: { avatars: false, dates: false, places: true, relationships: true } })
    expect(runtime.update).toHaveBeenCalledTimes(2)
    wrapper.unmount()
    expect(runtime.destroy).toHaveBeenCalledOnce()
  })

  it('destroys a pending-created runtime once when its latest update throws', async () => {
    const runtime = {
      destroy: vi.fn(), update: vi.fn(() => { throw new Error('初始图更新失败') }),
      fit: vi.fn(), relayout: vi.fn(),
    }
    let resolveRuntime!: (value: typeof runtime) => void
    const create = vi.fn(() => new Promise<typeof runtime>((resolve) => { resolveRuntime = resolve }))
    const graph = buildVisibleGraph(createDemoState(), {
      centerPersonId: 'person-lin-hai', mode: 'combined', generationsUp: 2, generationsDown: 2,
      collapsedPersonIds: new Set(),
    })
    const wrapper = mount(FamilyGraph, {
      props: {
        graph, density: { avatars: true, dates: true, places: true, relationships: true }, adapter: { create },
      },
    })
    resolveRuntime(runtime)
    await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toContain('初始图更新失败')
    expect(runtime.destroy).toHaveBeenCalledOnce()
    wrapper.unmount()
    expect(runtime.destroy).toHaveBeenCalledOnce()
  })
})

describe('Cytoscape graph presentation', () => {
  it('updates real node highlights and kinship labels without moving or zooming the graph', () => {
    const state = createDemoState()
    const graph = buildVisibleGraph(state, {
      centerPersonId: 'person-lin-chen', mode: 'combined', generationsUp: 2, generationsDown: 2, collapsedPersonIds: new Set(),
    })
    const density = { avatars: true, dates: true, places: true, relationships: true }
    const cy = cytoscape({ headless: true, elements: buildCytoscapeElements(graph, density) })
    try {
      cy.zoom(0.75)
      cy.pan({ x: 45, y: 60 })
      const node = cy.getElementById('person-lin-hai')
      const position = { ...node.position() }
      applyGraphAnnotations(cy, graph, density, {
        searchPersonIds: new Set(['person-lin-hai']),
        kinships: buildKinshipDescriptions(state.people, state.relationships, 'person-lin-chen'),
      })
      expect(node.hasClass('is-search-match')).toBe(true)
      expect(node.data('label')).toContain('\n爸爸')
      expect(node.data('kinship')).toBe('爸爸')
      expect(cy.zoom()).toBe(0.75)
      expect(cy.pan()).toEqual({ x: 45, y: 60 })
      expect(node.position()).toEqual(position)
      applyGraphAnnotations(cy, graph, density, { searchPersonIds: new Set(), kinships: new Map() })
      expect(node.hasClass('is-search-match')).toBe(false)
      expect(node.data('label')).not.toContain('爸爸')
    } finally { cy.destroy() }
  })

  it('keeps partner groups adjacent instead of allowing marriage lines to cross unrelated people', () => {
    const source = buildVisibleGraph(createDemoState(), {
      centerPersonId: 'person-lin-hai', mode: 'combined', generationsUp: 2, generationsDown: 2,
      collapsedPersonIds: new Set(),
    })
    const [first, second, third] = source.nodes.slice(0, 3)
    const graph = {
      ...source,
      nodes: [
        { ...first!, id: 'partner-a', generation: 0 },
        { ...second!, id: 'unrelated-m', generation: 0 },
        { ...third!, id: 'lineage-z', generation: 0 },
      ],
      edges: [{
        id: 'marriage-a-z', source: 'partner-a', target: 'lineage-z', label: '婚姻',
        lineStyle: 'solid' as const, category: 'partner' as const, type: 'married' as const,
      }],
    }

    const positions = buildFamilyAwarePositions(graph)
    const order = graph.nodes
      .slice()
      .sort((left, right) => positions.get(left.id)!.x - positions.get(right.id)!.x)
      .map(({ id }) => id)
    expect(Math.abs(order.indexOf('partner-a') - order.indexOf('lineage-z'))).toBe(1)
  })

  it('joins two explicitly recorded biological parents before connecting their child', () => {
    const source = buildVisibleGraph(createDemoState(), {
      centerPersonId: 'person-lin-hai', mode: 'combined', generationsUp: 2, generationsDown: 2,
      collapsedPersonIds: new Set(),
    })
    const [fatherNode, unrelatedNode, motherNode, childNode] = source.nodes.slice(0, 4)
    const graph = {
      ...source,
      nodes: [
        { ...fatherNode!, id: 'father-a', generation: 0 },
        { ...unrelatedNode!, id: 'unrelated-m', generation: 0 },
        { ...motherNode!, id: 'mother-z', generation: 0 },
        { ...childNode!, id: 'child', generation: 1 },
      ],
      edges: [
        {
          id: 'father-child', source: 'father-a', target: 'child', label: '亲生',
          lineStyle: 'solid' as const, category: 'parent' as const, type: 'biological' as const,
        },
        {
          id: 'mother-child', source: 'mother-z', target: 'child', label: '亲生',
          lineStyle: 'solid' as const, category: 'parent' as const, type: 'biological' as const,
        },
      ],
    }

    const positions = buildFamilyAwarePositions(graph)
    const parentOrder = graph.nodes
      .filter(({ generation }) => generation === 0)
      .sort((left, right) => positions.get(left.id)!.x - positions.get(right.id)!.x)
      .map(({ id }) => id)
    expect(Math.abs(parentOrder.indexOf('father-a') - parentOrder.indexOf('mother-z'))).toBe(1)

    const rendered = buildCytoscapeElements(graph, {
      avatars: false, dates: false, places: false, relationships: true,
    })
    const junction = rendered.find(({ group, data }) => group === 'nodes' && data?.junction === 'yes')
    expect(junction).toBeDefined()
    const familyEdges = rendered.filter(({ group, data }) => group === 'edges' && data?.familyId === junction!.data!.id)
    expect(familyEdges.filter(({ data }) => data?.familyRole === 'parent').map(({ data }) => data?.source).sort())
      .toEqual(['father-a', 'mother-z'])
    expect(familyEdges.find(({ data }) => data?.familyRole === 'child')?.data?.target).toBe('child')
  })

  it('does not invent a second biological parent from a spouse when only one parent is recorded', () => {
    const source = buildVisibleGraph(createDemoState(), {
      centerPersonId: 'person-lin-hai', mode: 'combined', generationsUp: 2, generationsDown: 2,
      collapsedPersonIds: new Set(),
    })
    const parent = source.nodes[0]!
    const spouse = source.nodes[1]!
    const child = source.nodes[2]!
    const graph = {
      ...source,
      nodes: [
        { ...parent, id: 'recorded-parent', generation: 0 },
        { ...spouse, id: 'spouse', generation: 0 },
        { ...child, id: 'child', generation: 1 },
      ],
      edges: [
        {
          id: 'parent-child', source: 'recorded-parent', target: 'child', label: '亲生',
          lineStyle: 'solid' as const, category: 'parent' as const, type: 'biological' as const,
        },
        {
          id: 'marriage', source: 'recorded-parent', target: 'spouse', label: '婚姻',
          lineStyle: 'solid' as const, category: 'partner' as const, type: 'married' as const,
        },
      ],
    }

    const rendered = buildCytoscapeElements(graph, {
      avatars: false, dates: false, places: false, relationships: true,
    })
    expect(rendered.some(({ group, data }) => group === 'nodes' && data?.junction === 'yes')).toBe(false)
    expect(rendered.find(({ data }) => data?.id === 'parent-child')?.data)
      .toMatchObject({ source: 'recorded-parent', target: 'child' })
  })

  it('provides distinct focused and muted styles for selected-person relationship context', () => {
    expect(familyGraphStylesheet.find(({ selector }) => selector === 'edge.is-focused')).toBeDefined()
    expect(familyGraphStylesheet.find(({ selector }) => selector === 'edge.is-muted')).toBeDefined()
    expect(familyGraphStylesheet.find(({ selector }) => selector === 'node.is-focused')).toBeDefined()
    expect(familyGraphStylesheet.find(({ selector }) => selector === 'node.is-muted')).toBeDefined()
  })

  it('does not evaluate person avatar data for family junction nodes', () => {
    const personStyle = familyGraphStylesheet.find(({ selector }) => selector === 'node[isPerson = "yes"]')
    const junctionStyle = familyGraphStylesheet.find(({ selector }) => selector === 'node[junction = "yes"]')

    expect(personStyle).toMatchObject({ style: { 'background-image': 'data(avatar)' } })
    expect(junctionStyle).toMatchObject({ style: { 'background-image': 'none' } })
    expect(familyGraphStylesheet.find(({ selector }) => selector === 'node')?.style)
      .not.toHaveProperty('background-image')
  })

  it('shows courtesy and art names only when requested and independently controls avatars', () => {
    const state = createDemoState()
    const person = state.people.find(({ id }) => id === 'person-lin-hai')!
    person.names.push(
      { value: '云舟', type: 'courtesy', primary: false },
      { value: '望潮居士', type: 'art', primary: false },
    )
    const graph = buildVisibleGraph(state, {
      centerPersonId: person.id,
      mode: 'combined',
      generationsUp: 2,
      generationsDown: 2,
      collapsedPersonIds: new Set(),
    })

    const namesVisible = buildCytoscapeElements(graph, {
      avatars: false,
      dates: false,
      places: false,
      relationships: false,
      names: true,
    }).find(({ group, data }) => group === 'nodes' && data?.id === person.id)!
    expect(namesVisible.data?.label).toContain('字 云舟 · 号 望潮居士')
    expect(namesVisible.data?.avatar).toBe('')

    const namesHidden = buildCytoscapeElements(graph, {
      avatars: true,
      dates: false,
      places: false,
      relationships: false,
      names: false,
    }).find(({ group, data }) => group === 'nodes' && data?.id === person.id)!
    expect(namesHidden.data?.label).toBe('林海')
    expect(namesHidden.data?.avatar).toBeTruthy()
  })

  it('keeps each relationship type in edge data and gives all nine a unique visual signature', () => {
    const graph = buildVisibleGraph(createDemoState(), {
      centerPersonId: 'person-lin-hai', mode: 'combined', generationsUp: 2, generationsDown: 2,
      collapsedPersonIds: new Set(),
    })
    const allTypes = ['biological', 'adoptive', 'step', 'guardian', 'engaged', 'married', 'partner', 'separated', 'divorced'] as const
    graph.edges = allTypes.map((type, index) => ({
      id: `edge-${type}`, source: graph.nodes[0]!.id, target: graph.nodes[1]!.id,
      label: type, lineStyle: 'solid', category: index < 4 ? 'parent' : 'partner', type,
    }))
    const edges = buildCytoscapeElements(graph, {
      avatars: false, dates: false, places: false, relationships: false,
    }).filter(({ group }) => group === 'edges')
    expect(edges.map(({ data }) => [data?.type, data?.label])).toEqual(allTypes.map((type) => [type, '']))

    const signatures = allTypes.map((type) => {
      const rule = familyGraphStylesheet.find(({ selector }) => selector === `edge[type = "${type}"]`)
      expect(rule).toBeDefined()
      return JSON.stringify(rule!.style)
    })
    expect(new Set(signatures).size).toBe(allTypes.length)
  })

  it('keeps independent click timers per node, recognizes same-node double click, and clears on destroy', async () => {
    vi.useFakeTimers()
    const onClick = vi.fn()
    const onDoubleClick = vi.fn()
    const taps = createNodeTapController({ onClick, onDoubleClick })
    taps.tap('person-a')
    taps.tap('person-b')
    await vi.advanceTimersByTimeAsync(220)
    expect(onClick.mock.calls).toEqual([['person-a'], ['person-b']])

    taps.tap('person-c')
    taps.tap('person-c')
    expect(onDoubleClick).toHaveBeenCalledWith('person-c')
    await vi.advanceTimersByTimeAsync(220)
    expect(onClick).not.toHaveBeenCalledWith('person-c')

    taps.tap('person-d')
    taps.destroy()
    await vi.runAllTimersAsync()
    expect(onClick).not.toHaveBeenCalledWith('person-d')
    vi.useRealTimers()
  })

  it('uses theme-aware edge routing, dash patterns, color tokens, directed arrows, self-loop styling, and deterministic network positions', () => {
    const baseEdgeRule = familyGraphStylesheet.find(({ selector }) => selector === 'edge')
    expect(baseEdgeRule?.style).toMatchObject({
      'curve-style': 'round-taxi',
      'control-point-step-size': 44,
    })
    const studioStylesheet = buildFamilyGraphStylesheet({ theme: 'studio', edgeRouting: 'auto' })
    expect(studioStylesheet.find(({ selector }) => selector === 'edge')?.style).toMatchObject({
      'curve-style': 'bezier',
      'control-point-step-size': 44,
    })
    expect(familyGraphStylesheet.find(({ selector }) => selector === 'edge[showArrow = "yes"]')?.style)
      .toMatchObject({ 'target-arrow-shape': 'triangle' })
    expect(familyGraphStylesheet.find(({ selector }) => selector === 'edge:loop')?.style)
      .toMatchObject({ 'curve-style': 'bezier', 'loop-direction': '-45deg' })
    expect(familyGraphStylesheet.find(({ selector }) => selector === 'edge[type = "custom"][relationLineStyle = "dash_dot"]')?.style)
      .toMatchObject({ 'line-style': 'dashed', 'line-dash-pattern': [6, 2, 1, 2] })
    expect(familyGraphStylesheet.find(({ selector }) => selector === 'edge[type = "custom"][colorToken = "amber"]')?.style)
      .toMatchObject({ 'line-color': '#B45309', 'target-arrow-color': '#B45309' })

    const graph = buildVisibleGraph(createDemoState(), {
      centerPersonId: 'person-lin-hai', mode: 'combined', generationsUp: 2, generationsDown: 2,
      collapsedPersonIds: new Set(),
    })
    const networkElements = buildCytoscapeElements(graph, {
      avatars: false, dates: false, places: false, relationships: true,
    }, 'network')
    expect(networkElements.some(({ group, data }) => group === 'nodes' && data?.junction === 'yes')).toBe(false)

    const posA = buildNetworkPositions(graph)
    const posB = buildNetworkPositions({ ...graph, nodes: [...graph.nodes].reverse(), edges: [...graph.edges].reverse() })
    expect([...posA.entries()].sort()).toEqual([...posB.entries()].sort())
    const uniqueCoords = new Set([...posA.values()].map(({ x, y }) => `${x},${y}`))
    expect(uniqueCoords.size).toBe(graph.nodes.length)
  })
})
