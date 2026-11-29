import { t } from '../i18n'
import {
  RELATIONSHIP_CERTAINTIES,
  RELATIONSHIP_TRADITION_MAX_LENGTH,
} from './relationTypes'
import type {
  BuiltinParentRelation,
  BuiltinPartnerRelation,
  DataIssue,
  GenealogyDate,
  ParentRelation,
  PartnerRelation,
  RelationType,
  Relationship,
  RelationshipCertainty,
  UUID,
} from './types'

const BUILTIN_PARENT_RELATIONS = new Set<BuiltinParentRelation>(['biological', 'adoptive', 'step', 'guardian'])
const PARENT_RELATIONS = new Set<ParentRelation>(['biological', 'adoptive', 'step', 'guardian', 'custom'])
const BUILTIN_PARTNER_RELATIONS = new Set<BuiltinPartnerRelation>([
  'engaged',
  'married',
  'partner',
  'separated',
  'divorced',
])
const PARTNER_RELATIONS = new Set<PartnerRelation>([
  'engaged',
  'married',
  'partner',
  'separated',
  'divorced',
  'custom',
])
const LINEAGE_RELATIONS = new Set<ParentRelation>(['biological', 'adoptive'])
const CERTAINTY_VALUES = new Set<RelationshipCertainty>(RELATIONSHIP_CERTAINTIES)
const DATE_PRECISIONS = new Set<GenealogyDate['precision']>([
  'exact',
  'about',
  'before',
  'after',
  'range',
  'unknown',
])

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isGenealogyDate(value: unknown): value is GenealogyDate {
  if (!isRecord(value)) return false
  return (
    typeof value.display === 'string' &&
    typeof value.precision === 'string' &&
    DATE_PRECISIONS.has(value.precision as GenealogyDate['precision']) &&
    (value.start === undefined || typeof value.start === 'string') &&
    (value.end === undefined || typeof value.end === 'string')
  )
}

export function isBuiltinParentRelation(type: string): type is BuiltinParentRelation {
  return BUILTIN_PARENT_RELATIONS.has(type as BuiltinParentRelation)
}

export function isBuiltinPartnerRelation(type: string): type is BuiltinPartnerRelation {
  return BUILTIN_PARTNER_RELATIONS.has(type as BuiltinPartnerRelation)
}

export function isRelationship(value: unknown): value is Relationship {
  if (!isRecord(value)) return false
  const hasValidBase =
    typeof value.id === 'string' &&
    typeof value.projectId === 'string' &&
    typeof value.fromPersonId === 'string' &&
    typeof value.toPersonId === 'string' &&
    typeof value.notes === 'string' &&
    Array.isArray(value.sourceIds) &&
    value.sourceIds.every((sourceId) => typeof sourceId === 'string') &&
    (value.start === undefined || isGenealogyDate(value.start)) &&
    (value.end === undefined || isGenealogyDate(value.end)) &&
    (value.placeId === undefined || typeof value.placeId === 'string') &&
    (value.relationTypeId === undefined || typeof value.relationTypeId === 'string') &&
    (value.certainty === undefined || (typeof value.certainty === 'string' && CERTAINTY_VALUES.has(value.certainty as RelationshipCertainty))) &&
    (value.tradition === undefined || typeof value.tradition === 'string')
  if (!hasValidBase || typeof value.type !== 'string') return false

  const isCustom = value.type === 'custom'
  if (isCustom && (typeof value.relationTypeId !== 'string' || !value.relationTypeId.trim())) return false
  if (!isCustom && value.relationTypeId !== undefined) return false

  if (value.category === 'parent') return PARENT_RELATIONS.has(value.type as ParentRelation)
  if (value.category === 'partner') return PARTNER_RELATIONS.has(value.type as PartnerRelation)
  if (value.category === 'association') return value.type === 'custom'
  return false
}

function relationTypeMap(relationTypes?: readonly RelationType[] | ReadonlyMap<UUID, RelationType>): ReadonlyMap<UUID, RelationType> | undefined {
  if (!relationTypes) return undefined
  if (relationTypes instanceof Map) return relationTypes
  return new Map((relationTypes as readonly RelationType[]).map((item) => [item.id, item]))
}

export function isSymmetricRelationship(
  relationship: Pick<Relationship, 'category' | 'relationTypeId'>,
  relationTypes?: readonly RelationType[] | ReadonlyMap<UUID, RelationType>,
): boolean {
  if (relationship.category === 'partner') return true
  if (relationship.category === 'parent') return false
  if (!relationship.relationTypeId) return false
  const lookup = relationTypeMap(relationTypes)
  return lookup?.get(relationship.relationTypeId)?.direction === 'symmetric'
}

export function normalizeRelationshipEndpoints<T extends Pick<Relationship, 'category' | 'relationTypeId' | 'fromPersonId' | 'toPersonId'>>(
  relationship: T,
  relationTypes?: readonly RelationType[] | ReadonlyMap<UUID, RelationType>,
): T {
  if (!isSymmetricRelationship(relationship, relationTypes)) return relationship
  if (relationship.fromPersonId.localeCompare(relationship.toPersonId) <= 0) return relationship
  return {
    ...relationship,
    fromPersonId: relationship.toPersonId,
    toPersonId: relationship.fromPersonId,
  }
}

export function relationshipUniquenessKey(
  relationship: Pick<Relationship, 'category' | 'type' | 'relationTypeId' | 'fromPersonId' | 'toPersonId'>,
  relationTypes?: readonly RelationType[] | ReadonlyMap<UUID, RelationType>,
): string {
  const normalized = normalizeRelationshipEndpoints(relationship, relationTypes)
  return `${normalized.category}\0${normalized.type}\0${normalized.relationTypeId ?? ''}\0${normalized.fromPersonId}\0${normalized.toPersonId}`
}

function relationshipIssue(
  relationship: Relationship,
  severity: DataIssue['severity'],
  code: string,
  message: string,
  origin?: DataIssue['origin'],
): DataIssue {
  return {
    id: `issue-${relationship.id}-${code}`,
    severity,
    code,
    message,
    targetType: 'relationship',
    targetId: relationship.id,
    ...(origin ? { origin } : {}),
  }
}

function isDuplicate(
  candidate: Relationship,
  existing: Relationship,
  lookup?: ReadonlyMap<UUID, RelationType>,
): boolean {
  if (candidate.id === existing.id || candidate.projectId !== existing.projectId) return false
  return relationshipUniquenessKey(candidate, lookup) === relationshipUniquenessKey(existing, lookup)
}

/**
 * Validate a relationship candidate against core structural rules.
 * Consistent with branchloom-core: self-relationships and kinship cycles are allowed
 * (surfaced as info notices during project inspection rather than blocked).
 */
export function validateRelationship(
  candidate: Relationship,
  existing: readonly Relationship[],
  relationTypes?: readonly RelationType[] | ReadonlyMap<UUID, RelationType>,
): DataIssue | undefined {
  const lookup = relationTypeMap(relationTypes)

  if (candidate.category === 'association' && candidate.type !== 'custom') {
    return relationshipIssue(
      candidate,
      'error',
      'invalid-association-type',
      t('关联关系必须使用自定义关系类型。'),
    )
  }

  if (candidate.category === 'parent' && !PARENT_RELATIONS.has(candidate.type)) {
    return relationshipIssue(
      candidate,
      'error',
      'invalid-parent-type',
      t('无效的亲子关系类型。'),
    )
  }

  if (candidate.category === 'partner' && !PARTNER_RELATIONS.has(candidate.type)) {
    return relationshipIssue(
      candidate,
      'error',
      'invalid-partner-type',
      t('无效的伴侣关系类型。'),
    )
  }

  if (candidate.type === 'custom') {
    if (!candidate.relationTypeId || !candidate.relationTypeId.trim()) {
      return relationshipIssue(
        candidate,
        'error',
        'missing-relation-type',
        t('自定义关系必须指定有效的关系类型。'),
      )
    }
    if (lookup) {
      const relationType = lookup.get(candidate.relationTypeId)
      if (!relationType || relationType.projectId !== candidate.projectId) {
        return relationshipIssue(
          candidate,
          'error',
          'relation-type-not-found',
          t('所引用的关系类型不存在于当前项目中。'),
        )
      }
      if (relationType.topology !== candidate.category) {
        return relationshipIssue(
          candidate,
          'error',
          'relation-type-topology-mismatch',
          t('关系分类与所选关系类型的拓扑原语不一致。'),
        )
      }
    }
  } else if (candidate.relationTypeId !== undefined) {
    return relationshipIssue(
      candidate,
      'error',
      'unexpected-relation-type',
      t('内置关系类型不能携带自定义关系类型引用。'),
    )
  }

  if (candidate.certainty !== undefined && !CERTAINTY_VALUES.has(candidate.certainty)) {
    return relationshipIssue(
      candidate,
      'error',
      'invalid-certainty',
      t('无效的关系确定性标记。'),
    )
  }

  if (candidate.tradition !== undefined && Array.from(candidate.tradition.trim()).length > RELATIONSHIP_TRADITION_MAX_LENGTH) {
    return relationshipIssue(
      candidate,
      'error',
      'tradition-too-long',
      t('传承或版本说明不能超过 {0} 个字符。', [RELATIONSHIP_TRADITION_MAX_LENGTH]),
    )
  }

  if (existing.some((relationship) => isDuplicate(candidate, relationship, lookup))) {
    return relationshipIssue(
      candidate,
      'warning',
      'duplicate-relationship',
      t('已存在相同类型的人物关系。'),
    )
  }

  return undefined
}

export function hasAncestorCycle(relationships: readonly Relationship[]): boolean {
  const childrenByParent = new Map<string, string[]>()
  for (const relationship of relationships) {
    if (relationship.category !== 'parent' || !LINEAGE_RELATIONS.has(relationship.type)) continue
    const children = childrenByParent.get(relationship.fromPersonId) ?? []
    children.push(relationship.toPersonId)
    childrenByParent.set(relationship.fromPersonId, children)
  }
  const visiting = new Set<string>()
  const visited = new Set<string>()

  for (const rootId of childrenByParent.keys()) {
    if (visited.has(rootId)) continue
    const stack: Array<{ personId: string; childIndex: number }> = [{ personId: rootId, childIndex: 0 }]
    visiting.add(rootId)

    while (stack.length > 0) {
      const frame = stack[stack.length - 1]!
      const children = childrenByParent.get(frame.personId) ?? []
      if (frame.childIndex >= children.length) {
        stack.pop()
        visiting.delete(frame.personId)
        visited.add(frame.personId)
        continue
      }

      const childId = children[frame.childIndex++]!
      if (visiting.has(childId)) return true
      if (visited.has(childId)) continue
      visiting.add(childId)
      stack.push({ personId: childId, childIndex: 0 })
    }
  }

  return false
}

/**
 * Produce non-blocking info notices for unconventional but valid relationship structures
 * (self-relationships and ancestor cycles), for presentation on the data-check / maintenance page.
 */
export function inspectRelationshipNotices(relationships: readonly Relationship[]): DataIssue[] {
  const notices: DataIssue[] = []
  for (const relationship of relationships) {
    if (relationship.fromPersonId === relationship.toPersonId) {
      notices.push(relationshipIssue(
        relationship,
        'info',
        'self-relationship',
        t('存在人物与自身的关系记录，请确认是否符合家谱或文献原貌。'),
        'derived',
      ))
    }
  }

  if (hasAncestorCycle(relationships)) {
    const cycleTarget = relationships.find((relationship) =>
      relationship.category === 'parent' && LINEAGE_RELATIONS.has(relationship.type))
    if (cycleTarget) {
      notices.push(relationshipIssue(
        cycleTarget,
        'info',
        'ancestor-cycle',
        t('存在亲属环路，请确认是否符合家谱或文献原貌。'),
        'derived',
      ))
    }
  }

  return notices
}
