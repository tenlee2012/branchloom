import { t } from '../../../shared/i18n'
import {
  formatCertaintyAndTraditionBadge,
  formatCustomRelationPerspectiveLabel,
} from '../../../shared/domain/relationTypes'
import type {
  BoundedFamilySlice,
  BuiltinParentRelation,
  BuiltinPartnerRelation,
  Person,
  RelationType,
  Relationship,
} from '../../../shared/domain/types'

export type MobileFamilyBranchKey = 'parents' | 'partners' | 'siblings' | 'children' | 'associations'

export interface MobileFamilyBranchItem {
  person: Person
  relationship: Relationship
  relationLabel: string
}

export interface MobileFamilyBranch {
  key: MobileFamilyBranchKey
  label: string
  hint: string
  items: MobileFamilyBranchItem[]
}

const parentLabels: Record<BuiltinParentRelation, string> = {
  get biological() { return t('亲生') },
  get adoptive() { return t('收养') },
  get step() { return t('继亲') },
  get guardian() { return t('监护') },
}

const partnerLabels: Record<BuiltinPartnerRelation, string> = {
  get engaged() { return t('订婚') },
  get married() { return t('婚姻') },
  get partner() { return t('伴侣') },
  get separated() { return t('分居') },
  get divorced() { return t('离异') },
}

function uniqueItems(items: MobileFamilyBranchItem[]): MobileFamilyBranchItem[] {
  return [...new Map(items.map((item) => [item.person.id, item])).values()]
}

function uniqueByRelationship(items: MobileFamilyBranchItem[]): MobileFamilyBranchItem[] {
  return [...new Map(items.map((item) => [item.relationship.id, item])).values()]
}

function resolvePerson(people: ReadonlyMap<string, Person>, personId: string): Person | undefined {
  const person = people.get(personId)
  return person?.deletedAt ? undefined : person
}

function withMetadataBadge(label: string, relationship: Relationship): string {
  const badge = formatCertaintyAndTraditionBadge(relationship.certainty, relationship.tradition)
  return badge ? `${label} ${badge}` : label
}

export function buildMobileFamilyBranches(
  slice: Pick<BoundedFamilySlice, 'people' | 'relationships'>,
  centerPersonId: string,
  relationTypes: readonly RelationType[] = [],
): MobileFamilyBranch[] {
  const people = new Map(slice.people.map((person) => [person.id, person]))
  const relationTypeMap = new Map(relationTypes.map((item) => [item.id, item]))
  const parents: MobileFamilyBranchItem[] = []
  const partners: MobileFamilyBranchItem[] = []
  const children: MobileFamilyBranchItem[] = []
  const associations: MobileFamilyBranchItem[] = []

  for (const relationship of slice.relationships) {
    if (relationship.category === 'parent' && relationship.toPersonId === centerPersonId) {
      const person = resolvePerson(people, relationship.fromPersonId)
      if (person) {
        const baseLabel = relationship.type === 'custom'
          ? (() => {
              const rt = relationship.relationTypeId ? relationTypeMap.get(relationship.relationTypeId) : undefined
              return rt ? formatCustomRelationPerspectiveLabel(rt, false) : t('自定义亲子')
            })()
          : t('{0}父母或监护人', [parentLabels[relationship.type]])
        parents.push({
          person,
          relationship,
          relationLabel: withMetadataBadge(baseLabel, relationship),
        })
      }
    }
    if (relationship.category === 'parent' && relationship.fromPersonId === centerPersonId) {
      const person = resolvePerson(people, relationship.toPersonId)
      if (person) {
        const baseLabel = relationship.type === 'custom'
          ? (() => {
              const rt = relationship.relationTypeId ? relationTypeMap.get(relationship.relationTypeId) : undefined
              return rt ? formatCustomRelationPerspectiveLabel(rt, true) : t('自定义亲子')
            })()
          : t('{0}子女或被监护人', [parentLabels[relationship.type]])
        children.push({
          person,
          relationship,
          relationLabel: withMetadataBadge(baseLabel, relationship),
        })
      }
    }
    if (relationship.category === 'partner'
      && (relationship.fromPersonId === centerPersonId || relationship.toPersonId === centerPersonId)) {
      const personId = relationship.fromPersonId === centerPersonId
        ? relationship.toPersonId
        : relationship.fromPersonId
      const person = resolvePerson(people, personId)
      if (person) {
        const baseLabel = relationship.type === 'custom'
          ? (relationship.relationTypeId ? relationTypeMap.get(relationship.relationTypeId)?.name : undefined) ?? t('自定义关系')
          : partnerLabels[relationship.type]
        partners.push({
          person,
          relationship,
          relationLabel: withMetadataBadge(baseLabel, relationship),
        })
      }
    }
    if (relationship.category === 'association'
      && (relationship.fromPersonId === centerPersonId || relationship.toPersonId === centerPersonId)) {
      const isCurrentFrom = relationship.fromPersonId === centerPersonId
      const personId = isCurrentFrom ? relationship.toPersonId : relationship.fromPersonId
      const person = resolvePerson(people, personId)
      if (person) {
        const rt = relationship.relationTypeId ? relationTypeMap.get(relationship.relationTypeId) : undefined
        const baseLabel = rt
          ? formatCustomRelationPerspectiveLabel(rt, isCurrentFrom)
          : t('关联关系')
        associations.push({
          person,
          relationship,
          relationLabel: withMetadataBadge(baseLabel, relationship),
        })
      }
    }
  }

  const parentIds = new Set(parents.map(({ person }) => person.id))
  const siblings = slice.relationships.flatMap((relationship): MobileFamilyBranchItem[] => {
    if (relationship.category !== 'parent'
      || !parentIds.has(relationship.fromPersonId)
      || relationship.toPersonId === centerPersonId) return []
    const person = resolvePerson(people, relationship.toPersonId)
    return person
      ? [{ person, relationship, relationLabel: t('共同父母或监护人') }]
      : []
  })

  const branches: MobileFamilyBranch[] = [
    {
      key: 'parents',
      label: t('父母与监护'),
      hint: t('向上一代'),
      items: uniqueItems(parents),
    },
    {
      key: 'partners',
      label: t('伴侣'),
      hint: t('共同生活'),
      items: uniqueItems(partners),
    },
    {
      key: 'siblings',
      label: t('兄弟姐妹'),
      hint: t('同代旁支'),
      items: uniqueItems(siblings),
    },
    {
      key: 'children',
      label: t('子女与被监护人'),
      hint: t('向下一代'),
      items: uniqueItems(children),
    },
  ]

  const uniqueAssociations = uniqueByRelationship(associations)
  if (uniqueAssociations.length > 0) {
    branches.push({
      key: 'associations',
      label: t('关联关系'),
      hint: t('其他关联关系'),
      items: uniqueAssociations,
    })
  }

  return branches
}
