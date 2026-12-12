// Local configuration only. Never source profiles from a room or HTTP request.
const rules = new Map([
  ['codex', [/^[a-z0-9][a-z0-9._-]{0,95}$/, ['none', 'minimal', 'low', 'medium', 'high', 'xhigh']]],
  ['claude', [/^(?:opus|sonnet|haiku|claude-(?:opus|sonnet|haiku)(?:-[0-9]+){1,5})$/, ['low', 'medium', 'high']]],
  ['agy', [/^gemini-[a-z0-9]+(?:-[a-z0-9]+)*$/, []]],
])

export function validateProfile(provider, raw = {}) {
  const rule = rules.get(provider)
  if (!rule) throw new Error('Unsupported profile provider')
  if (!raw || typeof raw !== 'object' || Array.isArray(raw) ||
      ![null, Object.prototype].includes(Object.getPrototypeOf(raw))) {
    throw new Error('Expected a provider profile object')
  }
  const profile = {}
  for (const key of Reflect.ownKeys(raw)) {
    const field = Object.getOwnPropertyDescriptor(raw, key)
    if (!field.enumerable || !Object.hasOwn(field, 'value') ||
        (key !== 'model' && key !== 'effort')) throw new Error('Unsupported provider profile option')
    const value = field.value
    if (typeof value !== 'string' || value.length > 96 ||
        (key === 'model' ? !rule[0].test(value) || value.includes('..') : !rule[1].includes(value))) {
      throw new Error('Unsupported provider profile value for ' + key)
    }
    profile[key] = value
  }
  if (provider === 'codex' && profile.effort && !profile.model) {
    throw new Error('Codex effort requires an explicit model')
  }
  return Object.freeze(profile)
}

// Supply model/list result.data from this signed-in app-server, not a static catalog.
export function codexTurnOptions(raw, models) {
  const profile = validateProfile('codex', raw)
  if (!profile.model) return profile
  const matches = Array.isArray(models)
    ? models.filter(row => row?.model === profile.model && row.hidden !== true) : []
  if (matches.length !== 1) throw new Error('Codex did not advertise this model unambiguously')
  const efforts = matches[0].supportedReasoningEfforts
  if (profile.effort && !(Array.isArray(efforts) && efforts.some(e => e?.reasoningEffort === profile.effort))) {
    throw new Error('Codex did not advertise this effort for the selected model')
  }
  return profile
}

export function claudeProfileArgs(raw) {
  const { model, effort } = validateProfile('claude', raw)
  return Object.freeze([...(model ? ['--model', model] : []), ...(effort ? ['--effort', effort] : [])])
}

export function agyProfileArgs(raw) {
  const { model } = validateProfile('agy', raw)
  return Object.freeze(model ? ['--model', model] : [])
}
