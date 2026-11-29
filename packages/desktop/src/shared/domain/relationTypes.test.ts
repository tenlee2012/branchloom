import { afterEach, describe, expect, it } from 'vitest'
import { setLocale } from '../i18n'
import {
  RELATION_COLOR_PALETTE,
  RELATION_COLOR_TOKENS,
  RELATION_LINE_STYLES,
  RELATION_LINE_STYLE_META,
  RELATION_TYPE_PRESETS,
  defaultDirectionForTopology,
  formatCertaintyAndTraditionBadge,
  formatCustomRelationPerspectiveLabel,
  formatRelationTypeSentence,
  isDirectionAllowedForTopology,
  normalizeRelationTypeName,
  sortRelationTypes,
  validateRelationType,
} from './relationTypes'
import {
  associationDisplayLabels,
  associationModeLabels,
  chartLayoutLabels,
  colorModeLabels,
  effectiveAssociationDisplay,
  newPublicationPlan,
  normalizePublicationPlan,
  type PublicationPlan,
} from './publication'
import {
  collectRelationshipMergeConflicts,
  createPersonMergePreview,
} from './personMerge'
import type { Person, RelationType, Relationship } from './types'

afterEach(() => {
  setLocale('zh-CN')
})

function makeRelationType(overrides: Partial<RelationType> = {}): RelationType {
  return {
    id: 'rt-1',
    projectId: 'project-1',
    revision: 1,
    topology: 'association',
    name: '师徒',
    direction: 'directed',
    fromRole: '师父',
    toRole: '徒弟',
    lineStyle: 'dash_dot',
    colorToken: 'amber',
    description: '传道授业',
    sortOrder: 10,
    createdAt: '2026-11-23T00:00:00.000Z',
    updatedAt: '2026-11-23T00:00:00.000Z',
    ...overrides,
  }
}

describe('relationTypes domain metadata and validation', () => {
  it('provides semantic palette, line styles, and valid built-in presets', () => {
    expect(RELATION_COLOR_TOKENS).toHaveLength(7)
    expect(RELATION_LINE_STYLES).toHaveLength(5)
    for (const token of RELATION_COLOR_TOKENS) {
      const meta = RELATION_COLOR_PALETTE[token]
      expect(meta.screenStroke).toMatch(/^#[0-9a-f]{6}$/i)
      expect(meta.printColor).toMatch(/^#[0-9a-f]{6}$/i)
      expect(meta.grayscaleTone).toMatch(/^#[0-9a-f]{6}$/i)
      expect(meta.label.length).toBeGreaterThan(0)
    }
    for (const style of RELATION_LINE_STYLES) {
      const meta = RELATION_LINE_STYLE_META[style]
      expect(meta.label.length).toBeGreaterThan(0)
    }

    expect(RELATION_TYPE_PRESETS.map((p) => p.key)).toEqual(['general-clan', 'myth-literature'])
    for (const preset of RELATION_TYPE_PRESETS) {
      const built: RelationType[] = []
      preset.entries.forEach((entry, index) => {
        const record = makeRelationType({ id: `${preset.key}-${index}`, ...entry })
        expect(validateRelationType(record, built)).toBeUndefined()
        built.push(record)
      })
    }
  })

  it('enforces topology-direction constraints, name uniqueness, and reference locks', () => {
    expect(defaultDirectionForTopology('parent')).toBe('directed')
    expect(defaultDirectionForTopology('partner')).toBe('symmetric')
    expect(isDirectionAllowedForTopology('parent', 'symmetric')).toBe(false)
    expect(isDirectionAllowedForTopology('partner', 'directed')).toBe(false)
    expect(isDirectionAllowedForTopology('association', 'directed')).toBe(true)
    expect(isDirectionAllowedForTopology('association', 'symmetric')).toBe(true)

    const mentor = makeRelationType({ id: 'rt-mentor', name: '师徒' })
    expect(validateRelationType(makeRelationType({ id: 'rt-dup', name: '  师徒  ' }), [mentor])).toBeDefined()
    expect(normalizeRelationTypeName('  Mentor   Link ')).toBe('mentor link')

    expect(validateRelationType(makeRelationType({ direction: 'directed', fromRole: '', toRole: '徒弟' }), [])).toBeDefined()
    expect(validateRelationType(makeRelationType({ direction: 'symmetric', fromRole: '', toRole: '' }), [])).toBeUndefined()
    expect(validateRelationType(makeRelationType({ sortOrder: 10_001 }), [])).toBeDefined()

    // Topology and direction cannot change while referenced
    expect(validateRelationType(
      { ...mentor, topology: 'parent' },
      [mentor],
      { existingRecord: mentor, isReferenced: true },
    )).toBeDefined()
    expect(validateRelationType(
      { ...mentor, direction: 'symmetric' },
      [mentor],
      { existingRecord: mentor, isReferenced: true },
    )).toBeDefined()
    // Visual metadata & name CAN still change while referenced
    expect(validateRelationType(
      { ...mentor, colorToken: 'purple', lineStyle: 'dotted' },
      [mentor],
      { existingRecord: mentor, isReferenced: true },
    )).toBeUndefined()
  })

  it('sorts deterministically and formats sentences, roles, and certainty badges', () => {
    const a = makeRelationType({ id: 'b', name: '随从', sortOrder: 20 })
    const b = makeRelationType({ id: 'a', name: '师徒', sortOrder: 10 })
    const c = makeRelationType({ id: 'c', name: '宿敌', sortOrder: 20, direction: 'symmetric', fromRole: '', toRole: '' })
    expect(sortRelationTypes([a, b, c]).map((item) => item.id)).toEqual(['a', 'c', 'b'])

    expect(formatRelationTypeSentence(b, '西勒诺斯', '狄俄尼索斯')).toBe('西勒诺斯（师父） → 狄俄尼索斯（徒弟）')
    expect(formatRelationTypeSentence(c, '狄俄尼索斯', '彭透斯')).toBe('狄俄尼索斯 ↔ 彭透斯（宿敌）')
    expect(formatCustomRelationPerspectiveLabel(b, true)).toBe('徒弟（师徒）')
    expect(formatCustomRelationPerspectiveLabel(b, false)).toBe('师父（师徒）')
    expect(formatCustomRelationPerspectiveLabel(c, true)).toBe('宿敌')
    expect(formatCertaintyAndTraditionBadge('confirmed')).toBe('')
    expect(formatCertaintyAndTraditionBadge('legendary', '俄耳甫斯教传统')).toBe('〔传说／异说：俄耳甫斯教传统〕')
    expect(formatCertaintyAndTraditionBadge('disputed')).toBe('〔存疑〕')
  })
})

describe('publication plan extensions', () => {
  it('sets spec defaults and handles traditional book & chart format fallbacks', () => {
    const traditional = newPublicationPlan('陈氏族谱', 'traditional')
    expect(traditional.scope.parentTypes).toContain('custom')
    expect(traditional.scope.associationMode).toBe('none')
    expect(traditional.scope.customRelationTypeIds).toEqual([])
    expect(traditional.chart.layout).toBe('generations')
    expect(traditional.chart.colorMode).toBe('grayscale')
    expect(traditional.chart.showEdgeLabels).toBe(true)

    expect(effectiveAssociationDisplay('chart', 'biographiesOnly')).toBe('cardsOnly')
    expect(effectiveAssociationDisplay('modern', 'biographiesOnly')).toBe('biographiesOnly')

    const legacyPlan: PublicationPlan = {
      ...newPublicationPlan('旧方案', 'chart'),
      scope: {
        mode: 'all',
        roots: [],
        generations: null,
        startGeneration: 1,
        partners: true,
        parentTypes: ['biological'],
        exclude: [],
      },
      chart: {
        tiled: true,
        fontSize: 10,
        overlapMm: 5,
        associationDisplay: 'biographiesOnly',
      },
    }
    const normalized = normalizePublicationPlan(legacyPlan)
    expect(normalized.scope.associationMode).toBe('none')
    expect(normalized.scope.customRelationTypeIds).toEqual([])
    expect(normalized.chart.layout).toBe('generations')
    expect(normalized.chart.colorMode).toBe('grayscale')
    expect(normalized.chart.associationDisplay).toBe('cardsOnly')
    expect(normalized.chart.showEdgeLabels).toBe(true)

    setLocale('en')
    expect(associationModeLabels.oneHop).toBe('Expand one hop via associations')
    expect(chartLayoutLabels.network).toBe('Relationship network chart')
    expect(associationDisplayLabels.cardsOnly).toBe('List associations on cards only')
    expect(colorModeLabels.color).toBe('Color mode')
  })
})

describe('person merge custom relationship conflicts', () => {
  const person = (id: string, name: string): Person => ({
    id,
    projectId: 'project-1',
    names: [{ value: name, type: 'personal', primary: true }],
    sex: 'unknown',
    status: 'unknown',
    biography: '',
    notes: '',
    sourceIds: [],
    updatedAt: '2026-01-01T00:00:00.000Z',
  })

  it('deduplicates symmetric custom associations by 5-tuple and detects certainty/tradition conflicts', () => {
    const rival = makeRelationType({ id: 'rt-rival', name: '宿敌', direction: 'symmetric', fromRole: '', toRole: '' })
    const mentor = makeRelationType({ id: 'rt-mentor', name: '师徒', direction: 'directed', fromRole: '师父', toRole: '徒弟' })
    const keep = person('p-keep', '狄俄尼索斯')
    const remove = person('p-remove', '巴克科斯')
    const pentheus = person('p-pentheus', '彭透斯')

    const relA: Relationship = {
      id: 'rel-a',
      projectId: 'project-1',
      category: 'association',
      type: 'custom',
      relationTypeId: 'rt-rival',
      fromPersonId: keep.id,
      toPersonId: pentheus.id,
      certainty: 'legendary',
      tradition: '欧里庇得斯《酒神的伴侣》',
      notes: '',
      sourceIds: [],
    }
    const relB: Relationship = {
      id: 'rel-b',
      projectId: 'project-1',
      category: 'association',
      type: 'custom',
      relationTypeId: 'rt-rival',
      fromPersonId: pentheus.id,
      toPersonId: remove.id,
      certainty: 'disputed',
      tradition: '荷马颂歌',
      notes: '',
      sourceIds: [],
    }
    const relMentor: Relationship = {
      id: 'rel-c',
      projectId: 'project-1',
      category: 'association',
      type: 'custom',
      relationTypeId: 'rt-mentor',
      fromPersonId: pentheus.id,
      toPersonId: remove.id,
      notes: '',
      sourceIds: [],
    }

    const conflicts = collectRelationshipMergeConflicts(
      [relA, relB, relMentor],
      keep.id,
      remove.id,
      [],
      [rival, mentor],
    )
    expect(conflicts).toHaveLength(1)
    expect(conflicts[0]!.fields).toEqual(['certainty', 'tradition'])

    const preview = createPersonMergePreview(
      {
        people: [keep, remove, pentheus],
        relationships: [relA, relB, relMentor],
        relationTypes: [rival, mentor],
        events: [],
        citations: [],
        attachmentLinks: [],
      },
      {
        keepPersonId: keep.id,
        removePersonId: remove.id,
        choices: {
          relationshipConflictChoices: [{
            relationshipIds: ['rel-a', 'rel-b'],
            fields: { certainty: 'rel-a', tradition: 'rel-b' },
          }],
        },
      },
    )

    // Rival merged into 1, mentor kept distinct -> total 2 relationships
    expect(preview.relationships).toHaveLength(2)
    const mergedRival = preview.relationships.find(({ relationTypeId }) => relationTypeId === 'rt-rival')!
    expect(mergedRival.certainty).toBe('legendary')
    expect(mergedRival.tradition).toBe('荷马颂歌')
  })
})
