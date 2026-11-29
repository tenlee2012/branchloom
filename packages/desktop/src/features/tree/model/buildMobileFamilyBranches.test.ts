import { describe, expect, it } from 'vitest'
import { createDemoState } from '../../../shared/fixtures/demoState'
import type {
  AssociationRelationship,
  BoundedFamilySlice,
  ParentRelationship,
  RelationType,
} from '../../../shared/domain/types'
import { buildMobileFamilyBranches } from './buildMobileFamilyBranches'

function demoSlice(): BoundedFamilySlice {
  const state = createDemoState()
  return {
    projectId: 'project-demo-family',
    centerPersonId: 'person-lin-hai',
    people: state.people,
    relationships: state.relationships,
    places: state.places,
    truncated: false,
    limits: { maxNodes: 200, maxEdges: 600, returnedNodes: 10, returnedEdges: 10 },
  }
}

describe('buildMobileFamilyBranches', () => {
  it('organizes direct relatives around the current center person', () => {
    const branches = buildMobileFamilyBranches(demoSlice(), 'person-lin-hai')
    const byKey = new Map(branches.map((branch) => [branch.key, branch]))

    expect(byKey.get('parents')?.items.map(({ person }) => person.id))
      .toEqual(['person-lin-guoqiang', 'person-zhou-suqin'])
    expect(byKey.get('partners')?.items.map(({ person }) => person.id))
      .toEqual(['person-chen-fang'])
    expect(byKey.get('children')?.items.map(({ person }) => person.id))
      .toEqual(['person-lin-chen', 'person-lin-xue'])
  })

  it('deduplicates siblings that share more than one recorded parent', () => {
    const branches = buildMobileFamilyBranches(demoSlice(), 'person-lin-chen')
    const siblings = branches.find(({ key }) => key === 'siblings')

    expect(siblings?.items.map(({ person }) => person.id))
      .toEqual(['person-lin-xue'])
  })

  it('keeps unconventional self relationships representable', () => {
    const slice = demoSlice()
    const selfRelationship: ParentRelationship = {
      id: 'relationship-self',
      projectId: slice.projectId,
      fromPersonId: 'person-lin-hai',
      toPersonId: 'person-lin-hai',
      category: 'parent',
      type: 'guardian',
      notes: '',
      sourceIds: [],
    }
    slice.relationships.push(selfRelationship)
    const branches = buildMobileFamilyBranches(slice, 'person-lin-hai')

    expect(branches.find(({ key }) => key === 'parents')?.items)
      .toContainEqual(expect.objectContaining({ relationship: selfRelationship }))
    expect(branches.find(({ key }) => key === 'children')?.items)
      .toContainEqual(expect.objectContaining({ relationship: selfRelationship }))
  })

  it('includes custom parent labels and an associations branch with directional roles', () => {
    const slice = demoSlice()
    const relationTypes: RelationType[] = [
      {
        id: 'rt-mentor',
        projectId: slice.projectId,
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
      },
      {
        id: 'rt-rival',
        projectId: slice.projectId,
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
    const mentorRel: AssociationRelationship = {
      id: 'rel-assoc-mentor',
      projectId: slice.projectId,
      category: 'association',
      type: 'custom',
      relationTypeId: 'rt-mentor',
      fromPersonId: 'person-lin-hai',
      toPersonId: 'person-zhao-wen',
      certainty: 'disputed',
      tradition: '家族口述',
      notes: '',
      sourceIds: [],
    }
    const rivalRel: AssociationRelationship = {
      id: 'rel-assoc-rival',
      projectId: slice.projectId,
      category: 'association',
      type: 'custom',
      relationTypeId: 'rt-rival',
      fromPersonId: 'person-lin-hai',
      toPersonId: 'person-zhao-wen',
      notes: '',
      sourceIds: [],
    }
    slice.relationships.push(mentorRel, rivalRel)

    const branches = buildMobileFamilyBranches(slice, 'person-lin-hai', relationTypes)
    const associations = branches.find(({ key }) => key === 'associations')
    expect(associations).toBeDefined()
    expect(associations?.items).toHaveLength(2)
    expect(associations?.items[0]?.relationLabel).toContain('徒弟（师徒）')
    expect(associations?.items[0]?.relationLabel).toContain('存疑')
    expect(associations?.items[1]?.relationLabel).toBe('宿敌')
  })
})
