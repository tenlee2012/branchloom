import relationship from 'relationship.js'
import { isDefinitelyReversedDateRange } from './date'
import { getPrimaryName } from './personNames'
import {
  formatCertaintyAndTraditionBadge,
  getRelationEndpointRole,
} from './relationTypes'
import type {
  Person,
  RelationDirection,
  RelationType,
  Relationship,
  RelationshipCertainty,
  UUID,
} from './types'

export interface KinshipDescription {
  label: string
  paths: string[]
}

export interface KinshipPathGroup {
  label: string
  paths: string[]
  length: number
  hasMorePaths?: boolean
}

export interface DirectAssociationSummary {
  relationshipId: UUID
  relationship: Relationship
  relationType?: RelationType
  relationTypeName: string
  direction: RelationDirection
  sourceRole: string
  targetRole: string
  fromSourceLabel: string
  fromTargetLabel: string
  sentence: string
  certainty?: RelationshipCertainty
  tradition?: string
  certaintyBadge: string
}

export interface PairKinshipAndAssociations {
  sourcePersonId: UUID
  targetPersonId: UUID
  kinshipGroups: KinshipPathGroup[]
  kinshipSummary: string
  associations: DirectAssociationSummary[]
}

interface Step {
  person: Person
  direction: 'parent' | 'child' | 'partner'
  relationship: Relationship
}

function gendered(person: Person, male: string, female: string, neutral: string): string {
  return person.sex === 'male' ? male : person.sex === 'female' ? female : neutral
}

function directTerm(
  { person, direction, relationship }: Step,
  relationTypesById?: ReadonlyMap<UUID, RelationType>,
): string {
  if (relationship.category === 'partner') {
    if (relationship.type === 'custom') {
      const relationType = relationship.relationTypeId ? relationTypesById?.get(relationship.relationTypeId) : undefined
      const base = relationType?.name || '自定义伴侣'
      return base + (relationship.end ? '（关系已结束）' : '')
    }
    const terms = {
      married: gendered(person, '老公', '老婆', '配偶'),
      divorced: gendered(person, '前夫', '前妻', '前配偶'),
      separated: gendered(person, '老公（分居）', '老婆（分居）', '配偶（分居）'),
      engaged: gendered(person, '未婚夫', '未婚妻', '订婚伴侣'),
      partner: '伴侣',
    }
    return terms[relationship.type] + (relationship.end && relationship.type !== 'divorced' ? '（关系已结束）' : '')
  }
  if (relationship.category === 'parent' && relationship.type === 'custom') {
    const relationType = relationship.relationTypeId ? relationTypesById?.get(relationship.relationTypeId) : undefined
    if (relationType) {
      return getRelationEndpointRole(relationType, direction === 'parent' ? 'from' : 'to')
    }
    return direction === 'parent' ? '自定义长辈' : '自定义晚辈'
  }
  if (relationship.type === 'guardian') return direction === 'parent' ? '监护人' : '被监护人'
  const prefix = { biological: '', adoptive: '养', step: '继' }[relationship.type as 'biological' | 'adoptive' | 'step']
  if (direction === 'parent') {
    return prefix
      ? gendered(person, `${prefix}父`, `${prefix}母`, `${prefix}父母`)
      : gendered(person, '爸爸', '妈妈', '父母')
  }
  return prefix
    ? gendered(person, `${prefix}子`, `${prefix}女`, `${prefix}子女`)
    : gendered(person, '儿子', '女儿', '子女')
}

// Only non-overlapping exact dates or recorded ranges establish seniority.
// Approximate or overlapping dates leave the order unspecified.
function seniority(source: Person, target: Person): 'older' | 'younger' | undefined {
  const left = source.birth
  const right = target.birth
  if (!left || !right || !['exact', 'range'].includes(left.precision)
    || !['exact', 'range'].includes(right.precision)) return undefined
  if (left.start && right.end && isDefinitelyReversedDateRange(left.start, right.end)) return 'older'
  if (right.start && left.end && isDefinitelyReversedDateRange(right.start, left.end)) return 'younger'
  return undefined
}

function siblingTerm(source: Person, target: Person, prefix = ''): string {
  const age = seniority(source, target)
  if (prefix) {
    return gendered(target,
      `${prefix}${age === 'older' ? '哥' : age === 'younger' ? '弟' : '兄弟'}`,
      `${prefix}${age === 'older' ? '姐' : age === 'younger' ? '妹' : '姐妹'}`,
      `${prefix}亲`)
  }
  return gendered(target,
    age === 'older' ? '哥哥' : age === 'younger' ? '弟弟' : '兄弟',
    age === 'older' ? '姐姐' : age === 'younger' ? '妹妹' : '姐妹',
    '兄弟姐妹')
}

function pathTerm(
  source: Person,
  path: Step[],
  relationTypesById?: ReadonlyMap<UUID, RelationType>,
): string {
  const target = path.at(-1)!.person
  const fallback = () => path.map((step) => directTerm(step, relationTypesById)).join('的')
  const pattern = path.map(({ direction }) => ({ parent: 'U', child: 'D', partner: 'S' })[direction]).join('')
  if (path.length === 1) return fallback()
  if (path.every(({ relationship }) => relationship.type === 'biological')) {
    const first = path[0]!.person
    if (/^U{4,}$/.test(pattern)) return `老祖宗（上 ${path.length} 代）`
    if (/^D{4,}$/.test(pattern)) return `后辈（下 ${path.length} 代）`
    switch (pattern) {
      case 'UU':
        if (first.sex === 'male') return gendered(target, '爷爷', '奶奶', '祖父母')
        if (first.sex === 'female') return gendered(target, '外公', '外婆', '外祖父母')
        break
      case 'DD':
        if (first.sex === 'male') return gendered(target, '孙子', '孙女', '孙辈')
        if (first.sex === 'female') return gendered(target, '外孙', '外孙女', '外孙辈')
        break
      case 'UD': return siblingTerm(source, target)
      case 'UUD':
        if (first.sex === 'female') return gendered(target, '舅舅', '姨妈', '妈妈的兄弟姐妹')
        if (first.sex === 'male') {
          const age = seniority(first, target)
          return gendered(target, age === 'older' ? '伯伯' : age === 'younger' ? '叔叔' : '伯伯 / 叔叔', '姑姑', '爸爸的兄弟姐妹')
        }
        break
      case 'UDD':
        if (path[1]!.person.sex === 'male') return gendered(target, '侄子', '侄女', '侄辈')
        if (path[1]!.person.sex === 'female') return gendered(target, '外甥', '外甥女', '外甥辈')
        break
      case 'UUDD': {
        const relative = path[2]!.person
        if (first.sex === 'male' && relative.sex === 'male') return siblingTerm(source, target, '堂')
        if (first.sex === 'female' || relative.sex === 'female') return siblingTerm(source, target, '表')
        break
      }
      case 'UUU':
        if (path.slice(0, 2).every(({ person }) => person.sex === 'male')) return gendered(target, '太爷爷', '太奶奶', '曾祖父母')
        break
      case 'DDD':
        if (path.slice(0, 2).every(({ person }) => person.sex === 'male')) return gendered(target, '曾孙', '曾孙女', '曾孙辈')
        break
    }
  }
  // Do not turn a parent's spouse into an inferred parent, or a spouse's child
  // into an inferred child. Non-biological and former relationships stay explicit.
  if (path.every(({ relationship }) => relationship.type === 'biological'
    || (relationship.type === 'married' && !relationship.end))) {
    if (pattern === 'SU') {
      if (path[0]!.person.sex === 'male') return gendered(target, '公公', '婆婆', '配偶的父母')
      if (path[0]!.person.sex === 'female') return gendered(target, '岳父', '岳母', '配偶的父母')
    }
    if (pattern === 'DS') {
      if (path[0]!.person.sex === 'male' && target.sex === 'female') return '儿媳'
      if (path[0]!.person.sex === 'female' && target.sex === 'male') return '女婿'
    }
  }
  return calculatorTerm(source, path, relationTypesById) ?? fallback()
}

function calculatorTerm(
  source: Person,
  path: Step[],
  relationTypesById?: ReadonlyMap<UUID, RelationType>,
): string | undefined {
  const binary = (person: Person) => person.sex === 'male' || person.sex === 'female'
  if (!path.every(({ person, relationship: relation }, index) => {
    if (!binary(person)) return false
    if (relation.type === 'biological') return true
    const previous = index ? path[index - 1]!.person : source
    return relation.type === 'married' && !relation.end && binary(previous) && previous.sex !== person.sex
  })) return undefined
  // The calculator assumes conventional family identities. Avoid its spouse /
  // parent shortcuts where the graph has not actually recorded those identities.
  if (path.some((step, index) => index > 0 && (
    (path[index - 1]!.direction === 'partner' && step.direction !== 'parent')
    || (path[index - 1]!.direction === 'parent' && step.direction === 'partner')
  ))) return undefined
  if (path.length > 6) return '远房亲戚'
  const terms: string[] = []
  for (let index = 0; index < path.length; index += 1) {
    const step = path[index]!
    const next = path[index + 1]
    if (step.direction === 'parent' && next?.direction === 'child') {
      // These are distinct people sharing a recorded parent, never "myself".
      terms.push(siblingTerm(index ? path[index - 1]!.person : source, next.person))
      index += 1
    } else terms.push(directTerm(step, relationTypesById))
  }
  const labels = relationship({ text: terms.join('的'), sex: source.sex === 'male' ? 1 : source.sex === 'female' ? 0 : -1, optimal: false })
    .filter((label) => label !== '自己')
  return labels.length ? [...new Set(labels)].join(' / ') : undefined
}

function englishDirectTerm(
  { person, direction, relationship }: Step,
  relationTypesById?: ReadonlyMap<UUID, RelationType>,
): string {
  if (relationship.category === 'partner') {
    if (relationship.type === 'custom') {
      const relationType = relationship.relationTypeId ? relationTypesById?.get(relationship.relationTypeId) : undefined
      const base = relationType?.name || 'custom partner'
      return base + (relationship.end ? ' (ended)' : '')
    }
    const terms = {
      married: gendered(person, 'husband', 'wife', 'spouse'),
      divorced: gendered(person, 'ex-husband', 'ex-wife', 'former spouse'),
      separated: gendered(person, 'husband (separated)', 'wife (separated)', 'spouse (separated)'),
      engaged: gendered(person, 'fiancé', 'fiancée', 'engaged partner'),
      partner: 'partner',
    }
    return terms[relationship.type] + (relationship.end && relationship.type !== 'divorced' ? ' (ended)' : '')
  }
  if (relationship.category === 'parent' && relationship.type === 'custom') {
    const relationType = relationship.relationTypeId ? relationTypesById?.get(relationship.relationTypeId) : undefined
    if (relationType) {
      return getRelationEndpointRole(relationType, direction === 'parent' ? 'from' : 'to')
    }
    return direction === 'parent' ? 'custom parent' : 'custom child'
  }
  if (relationship.type === 'guardian') return direction === 'parent' ? 'guardian' : 'ward'
  const term = direction === 'parent'
    ? gendered(person, 'father', 'mother', 'parent')
    : gendered(person, 'son', 'daughter', 'child')
  if (relationship.type === 'adoptive') return `${direction === 'parent' ? 'adoptive' : 'adopted'} ${term}`
  if (relationship.type === 'step') return `step${term}`
  return term
}

function englishPathTerm(
  source: Person,
  path: Step[],
  relationTypesById?: ReadonlyMap<UUID, RelationType>,
): string {
  if (path.length === 1) return englishDirectTerm(path[0]!, relationTypesById)
  const target = path.at(-1)!.person
  const pattern = path.map(({ direction }) => ({ parent: 'U', child: 'D', partner: 'S' })[direction]).join('')
  if (path.every(({ relationship }) => relationship.type === 'biological')) {
    if (/^U{2,}$/.test(pattern)) {
      if (path.length >= 4) return `ancestor (${path.length} generations up)`
      return `${path.length === 3 ? 'great-' : ''}${gendered(target, 'grandfather', 'grandmother', 'grandparent')}`
    }
    if (/^D{2,}$/.test(pattern)) {
      if (path.length >= 4) return `descendant (${path.length} generations down)`
      return `${path.length === 3 ? 'great-' : ''}${gendered(target, 'grandson', 'granddaughter', 'grandchild')}`
    }
    if (pattern === 'UD') {
      const age = seniority(source, target)
      return `${age ? `${age} ` : ''}${gendered(target, 'brother', 'sister', 'sibling')}`
    }
    if (pattern === 'UUD') return gendered(target, 'uncle', 'aunt', "parent's sibling")
    if (pattern === 'UDD') return gendered(target, 'nephew', 'niece', "sibling's child")
    if (pattern === 'UUDD') return 'cousin'
  }
  if (path.every(({ relationship }) => relationship.type === 'biological'
    || (relationship.type === 'married' && !relationship.end))) {
    if (pattern === 'SU') return gendered(target, 'father-in-law', 'mother-in-law', 'parent-in-law')
    if (pattern === 'DS') return gendered(target, 'son-in-law', 'daughter-in-law', 'child-in-law')
  }
  // Preserve each recorded step for complex, non-biological or former relationships.
  return path.map((step) => englishDirectTerm(step, relationTypesById)).join("'s ")
}

function buildKinshipAdjacency(
  people: readonly Person[],
  relationships: readonly Relationship[],
  projectId: string,
): { personById: Map<string, Person>; adjacent: Map<string, Step[]> } {
  const personById = new Map(people
    .filter(({ projectId: idProject, deletedAt }) => idProject === projectId && !deletedAt)
    .map((person) => [person.id, person]))
  const adjacent = new Map<string, Step[]>()
  const add = (from: string, step: Step) => {
    const steps = adjacent.get(from) ?? []
    steps.push(step)
    adjacent.set(from, steps)
  }
  for (const rel of [...relationships].sort((a, b) => a.id.localeCompare(b.id))) {
    if (rel.projectId !== projectId || rel.category === 'association') continue
    const from = personById.get(rel.fromPersonId)
    const to = personById.get(rel.toPersonId)
    if (!from || !to || from.id === to.id) continue
    add(from.id, { person: to, direction: rel.category === 'parent' ? 'child' : 'partner', relationship: rel })
    add(to.id, { person: from, direction: rel.category === 'parent' ? 'parent' : 'partner', relationship: rel })
  }
  return { personById, adjacent }
}

function formatStepPath(
  source: Person,
  path: Step[],
  language: 'zh-CN' | 'en',
  relationTypesById?: ReadonlyMap<UUID, RelationType>,
): string {
  return [
    getPrimaryName(source),
    ...path.map((step) => language === 'en'
      ? `${englishDirectTerm(step, relationTypesById)}: ${getPrimaryName(step.person)}`
      : `${directTerm(step, relationTypesById)}：${getPrimaryName(step.person)}`),
  ].join(' → ')
}

/** Derive display-only terms from recorded shortest kinship paths in the loaded family.
 * Equal-length paths are retained, with a per-person cap to bound dense graphs.
 * Non-kinship association edges are excluded; missing records, project boundaries and cycles never imply new relationships.
 */
export function buildKinshipDescriptions(
  people: readonly Person[],
  relationships: readonly Relationship[],
  sourcePersonId: string,
  language: 'zh-CN' | 'en' = 'zh-CN',
  relationTypes: readonly RelationType[] = [],
): Map<string, KinshipDescription> {
  const result = new Map<string, KinshipDescription>()
  const source = people.find(({ id, deletedAt }) => id === sourcePersonId && !deletedAt)
  if (!source) return result
  const relationTypesById = new Map(relationTypes.map((item) => [item.id, item]))
  const { adjacent } = buildKinshipAdjacency(people, relationships, source.projectId)

  const pathsById = new Map<string, Step[][]>([[source.id, [[]]]])
  const morePaths = new Set<string>()
  const queue: Array<{ personId: string; path: Step[] }> = [{ personId: source.id, path: [] }]
  for (let index = 0; index < queue.length; index += 1) {
    const { personId, path } = queue[index]!
    for (const step of adjacent.get(personId) ?? []) {
      const paths = pathsById.get(step.person.id) ?? []
      if (paths.length && paths[0]!.length !== path.length + 1) continue
      if (morePaths.has(personId)) morePaths.add(step.person.id)
      if (paths.length >= 8) {
        morePaths.add(step.person.id)
        continue
      }
      const next = [...path, step]
      paths.push(next)
      pathsById.set(step.person.id, paths)
      queue.push({ personId: step.person.id, path: next })
    }
  }

  result.set(source.id, { label: language === 'en' ? 'Self' : '本人', paths: [getPrimaryName(source)] })
  for (const [personId, paths] of pathsById) {
    if (personId === source.id) continue
    const labels = [...new Set(paths.map((path) => language === 'en'
      ? englishPathTerm(source, path, relationTypesById)
      : pathTerm(source, path, relationTypesById)))].sort((a, b) => a.localeCompare(b, language))
    result.set(personId, {
      label: labels.join(' / ') + (morePaths.has(personId) ? language === 'en' ? ' and others' : ' 等' : ''),
      paths: [...new Set(paths.map((path) => formatStepPath(source, path, language, relationTypesById)))],
    })
  }
  return result
}

/**
 * Find multiple shortest edge-independent kinship path groups between two people.
 * Example: spouses who are also siblings return both groups so the UI can display
 * "配偶；同时也是兄妹" / "wife; also sister".
 */
export function findIndependentKinshipPaths(
  people: readonly Person[],
  relationships: readonly Relationship[],
  sourcePersonId: string,
  targetPersonId: string,
  language: 'zh-CN' | 'en' = 'zh-CN',
  relationTypes: readonly RelationType[] = [],
  options: { maxGroups?: number; maxDepth?: number } = {},
): KinshipPathGroup[] {
  const source = people.find(({ id, deletedAt }) => id === sourcePersonId && !deletedAt)
  if (!source) return []
  const target = people.find(({ id, projectId, deletedAt }) => id === targetPersonId && projectId === source.projectId && !deletedAt)
  if (!target) return []
  if (source.id === target.id) {
    return [{ label: language === 'en' ? 'Self' : '本人', paths: [getPrimaryName(source)], length: 0 }]
  }

  const maxGroups = Math.max(1, options.maxGroups ?? 4)
  const maxDepth = Math.max(1, options.maxDepth ?? 6)
  const relationTypesById = new Map(relationTypes.map((item) => [item.id, item]))
  const { adjacent } = buildKinshipAdjacency(people, relationships, source.projectId)
  const blockedEdgeIds = new Set<UUID>()
  const groups: KinshipPathGroup[] = []
  const seenLabels = new Set<string>()

  for (let iteration = 0; iteration < maxGroups; iteration += 1) {
    const pathsById = new Map<string, Step[][]>([[source.id, [[]]]])
    const morePaths = new Set<string>()
    const queue: Array<{ personId: string; path: Step[] }> = [{ personId: source.id, path: [] }]
    let targetDepth: number | undefined

    for (let index = 0; index < queue.length; index += 1) {
      const { personId, path } = queue[index]!
      if (targetDepth !== undefined && path.length >= targetDepth) continue
      if (path.length >= maxDepth) continue
      for (const step of adjacent.get(personId) ?? []) {
        if (blockedEdgeIds.has(step.relationship.id)) continue
        if (step.person.id === source.id || path.some(({ person }) => person.id === step.person.id)) continue
        const existingPaths = pathsById.get(step.person.id) ?? []
        if (existingPaths.length && existingPaths[0]!.length !== path.length + 1) continue
        if (morePaths.has(personId)) morePaths.add(step.person.id)
        if (existingPaths.length >= 8) {
          morePaths.add(step.person.id)
          continue
        }
        const next = [...path, step]
        existingPaths.push(next)
        pathsById.set(step.person.id, existingPaths)
        if (step.person.id === target.id) {
          targetDepth = next.length
        } else {
          queue.push({ personId: step.person.id, path: next })
        }
      }
    }

    const foundPaths = pathsById.get(target.id)
    if (!foundPaths || foundPaths.length === 0) break

    const labels = [...new Set(foundPaths.map((path) => language === 'en'
      ? englishPathTerm(source, path, relationTypesById)
      : pathTerm(source, path, relationTypesById)))].sort((a, b) => a.localeCompare(b, language))
    const hasMore = morePaths.has(target.id)
    const label = labels.join(' / ') + (hasMore ? (language === 'en' ? ' and others' : ' 等') : '')
    const formattedPaths = [...new Set(foundPaths.map((path) => formatStepPath(source, path, language, relationTypesById)))]

    for (const path of foundPaths) {
      for (const step of path) blockedEdgeIds.add(step.relationship.id)
    }

    if (!seenLabels.has(label)) {
      seenLabels.add(label)
      groups.push({
        label,
        paths: formattedPaths,
        length: foundPaths[0]!.length,
        ...(hasMore ? { hasMorePaths: true } : {}),
      })
    }
  }

  return groups
}

export function formatIndependentKinshipSummary(
  groups: readonly KinshipPathGroup[],
  language: 'zh-CN' | 'en' = 'zh-CN',
): string {
  if (groups.length === 0) return ''
  if (groups.length === 1) return groups[0]!.label
  const secondary = groups.slice(1).map((group) => group.label)
  return language === 'en'
    ? `${groups[0]!.label}; also ${secondary.join('; ')}`
    : `${groups[0]!.label}；同时也是${secondary.join('、')}`
}

/**
 * Extract direct non-kinship `association` relationships between two people
 * with bidirectional role labels and formatted preview sentences.
 */
export function extractDirectAssociations(
  people: readonly Person[],
  relationships: readonly Relationship[],
  relationTypes: readonly RelationType[],
  sourcePersonId: string,
  targetPersonId: string,
  language: 'zh-CN' | 'en' = 'zh-CN',
): DirectAssociationSummary[] {
  const source = people.find(({ id, deletedAt }) => id === sourcePersonId && !deletedAt)
  if (!source) return []
  const target = people.find(({ id, projectId, deletedAt }) => id === targetPersonId && projectId === source.projectId && !deletedAt)
  if (!target) return []

  const relationTypesById = new Map(
    relationTypes
      .filter(({ projectId }) => projectId === source.projectId)
      .map((item) => [item.id, item]),
  )
  const sourceName = getPrimaryName(source)
  const targetName = getPrimaryName(target)

  const matching = relationships.filter((rel) =>
    rel.projectId === source.projectId
    && rel.category === 'association'
    && (
      (rel.fromPersonId === source.id && rel.toPersonId === target.id)
      || (rel.fromPersonId === target.id && rel.toPersonId === source.id)
    ))

  return matching
    .map((rel): DirectAssociationSummary => {
      const relationType = rel.relationTypeId ? relationTypesById.get(rel.relationTypeId) : undefined
      const relationTypeName = relationType?.name ?? (language === 'en' ? 'Custom association' : '自定义关联')
      const direction: RelationDirection = relationType?.direction ?? 'symmetric'
      const sourceIsFrom = rel.fromPersonId === source.id

      let sourceRole = relationTypeName
      let targetRole = relationTypeName
      let fromSourceLabel = relationTypeName
      let fromTargetLabel = relationTypeName
      let sentence: string

      if (relationType && direction === 'directed') {
        const fromRole = getRelationEndpointRole(relationType, 'from')
        const toRole = getRelationEndpointRole(relationType, 'to')
        sourceRole = sourceIsFrom ? fromRole : toRole
        targetRole = sourceIsFrom ? toRole : fromRole
        fromSourceLabel = targetRole === relationTypeName
          ? relationTypeName
          : (language === 'en' ? `${targetRole} (${relationTypeName})` : `${targetRole}（${relationTypeName}）`)
        fromTargetLabel = sourceRole === relationTypeName
          ? relationTypeName
          : (language === 'en' ? `${sourceRole} (${relationTypeName})` : `${sourceRole}（${relationTypeName}）`)
        sentence = sourceIsFrom
          ? (language === 'en'
              ? `${sourceName} (${sourceRole}) → ${targetName} (${targetRole})`
              : `${sourceName}（${sourceRole}） → ${targetName}（${targetRole}）`)
          : (language === 'en'
              ? `${targetName} (${targetRole}) → ${sourceName} (${sourceRole})`
              : `${targetName}（${targetRole}） → ${sourceName}（${sourceRole}）`)
      } else {
        if (relationType) {
          sourceRole = getRelationEndpointRole(relationType, 'from')
          targetRole = getRelationEndpointRole(relationType, 'to')
        }
        sentence = language === 'en'
          ? `${sourceName} ↔ ${targetName} (${relationTypeName})`
          : `${sourceName} ↔ ${targetName}（${relationTypeName}）`
      }

      return {
        relationshipId: rel.id,
        relationship: rel,
        relationType,
        relationTypeName,
        direction,
        sourceRole,
        targetRole,
        fromSourceLabel,
        fromTargetLabel,
        sentence,
        certainty: rel.certainty,
        tradition: rel.tradition,
        certaintyBadge: formatCertaintyAndTraditionBadge(rel.certainty, rel.tradition),
      }
    })
    .sort((left, right) =>
      (left.relationType?.sortOrder ?? 0) - (right.relationType?.sortOrder ?? 0)
      || left.relationTypeName.localeCompare(right.relationTypeName, language)
      || left.relationshipId.localeCompare(right.relationshipId))
}

export function describePersonKinshipAndAssociations(
  people: readonly Person[],
  relationships: readonly Relationship[],
  relationTypes: readonly RelationType[],
  sourcePersonId: string,
  targetPersonId: string,
  language: 'zh-CN' | 'en' = 'zh-CN',
): PairKinshipAndAssociations {
  const kinshipGroups = findIndependentKinshipPaths(
    people,
    relationships,
    sourcePersonId,
    targetPersonId,
    language,
    relationTypes,
  )
  const associations = extractDirectAssociations(
    people,
    relationships,
    relationTypes,
    sourcePersonId,
    targetPersonId,
    language,
  )
  return {
    sourcePersonId,
    targetPersonId,
    kinshipGroups,
    kinshipSummary: formatIndependentKinshipSummary(kinshipGroups, language),
    associations,
  }
}
