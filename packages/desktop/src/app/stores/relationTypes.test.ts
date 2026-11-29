import { beforeEach, describe, expect, it } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { BrowserPrototypeRepository } from '../../shared/repository/BrowserPrototypeRepository'
import { isRelationTypeInUseError, type PrototypeStorage } from '../../shared/repository/storage'
import { useRelationTypesStore } from './relationTypes'

class MemoryStorage implements PrototypeStorage {
  private readonly values = new Map<string, string>()
  get length() { return this.values.size }
  getItem(key: string) { return this.values.get(key) ?? null }
  key(index: number) { return [...this.values.keys()][index] ?? null }
  removeItem(key: string) { this.values.delete(key) }
  setItem(key: string, value: string) { this.values.set(key, value) }
}

const PROJECT_ID = 'project-demo-family'

describe('useRelationTypesStore', () => {
  let repository: BrowserPrototypeRepository

  beforeEach(() => {
    setActivePinia(createPinia())
    let idCounter = 0
    repository = new BrowserPrototypeRepository({
      storage: new MemoryStorage(),
      idFactory: () => `rt-gen-${++idCounter}`,
      clock: () => '2026-11-24T00:00:00.000Z',
    })
  })

  it('loads, saves, imports presets, reorders, checks usage, and handles protected deletion', async () => {
    const store = useRelationTypesStore()

    expect(await store.load(repository, PROJECT_ID)).toEqual([])
    expect(store.activeProjectId).toBe(PROJECT_ID)

    const imported = await store.importPreset(repository, PROJECT_ID, 'myth-literature')
    expect(imported.created.length).toBeGreaterThanOrEqual(5)
    expect(store.byTopology.association.length).toBeGreaterThanOrEqual(4)
    expect(store.byTopology.parent.length).toBeGreaterThanOrEqual(1)

    // Reorder within association topology
    const initialAssocIds = store.byTopology.association.map(({ id }) => id)
    await store.moveOrder(repository, PROJECT_ID, initialAssocIds[1]!, 'up')
    expect(store.byTopology.association[0]!.id).toBe(initialAssocIds[1])
    expect(store.byTopology.association[1]!.id).toBe(initialAssocIds[0])

    // Create a custom partner relation type
    const created = await store.save(repository, {
      id: 'rt-custom-partner',
      projectId: PROJECT_ID,
      topology: 'partner',
      name: '盟约伴侣',
      direction: 'symmetric',
      fromRole: '',
      toRole: '',
      lineStyle: 'long_dashed',
      colorToken: 'blue',
      description: '测试伴侣扩展',
      sortOrder: 5,
      createdAt: '',
      updatedAt: '',
    })
    expect(store.byId.get(created.id)?.name).toBe('盟约伴侣')
    expect(store.byTopology.partner.map(({ id }) => id)).toEqual([created.id])

    // Attach a relationship and confirm delete fails with RELATION_TYPE_IN_USE
    const mentor = store.byTopology.association.find(({ name }) => name === '师徒')!
    await repository.saveRelationship({
      id: 'rel-mentor-1',
      projectId: PROJECT_ID,
      category: 'association',
      type: 'custom',
      relationTypeId: mentor.id,
      fromPersonId: 'person-lin-hai',
      toPersonId: 'person-chen-fang',
      notes: '',
      sourceIds: [],
    })

    const usage = await store.getUsage(repository, PROJECT_ID, mentor.id)
    expect(usage).toEqual({ relationships: 1, publicationPlans: 0 })
    await expect(store.remove(repository, PROJECT_ID, mentor.id))
      .rejects.toSatisfy((error) => isRelationTypeInUseError(error))
    expect(store.error).toContain('RELATION_TYPE_IN_USE')

    // Deleting an unused type succeeds and removes it from store state
    await store.remove(repository, PROJECT_ID, created.id)
    expect(store.byId.has(created.id)).toBe(false)

    store.clear(PROJECT_ID)
    expect(store.relationTypes).toEqual([])
  })
})
