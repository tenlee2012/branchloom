export type RelationTypesTopbarAction = 'import-preset' | 'create'

export const RELATION_TYPES_TOPBAR_ACTION_EVENT = 'branchloom:relation-types-topbar-action'

export function dispatchRelationTypesTopbarAction(action: RelationTypesTopbarAction): void {
  window.dispatchEvent(new CustomEvent<RelationTypesTopbarAction>(RELATION_TYPES_TOPBAR_ACTION_EVENT, { detail: action }))
}
