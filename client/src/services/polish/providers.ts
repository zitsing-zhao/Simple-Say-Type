import type { AiProviderInfo } from './contract'

// Default models verified from public documentation (2026-12):
// - Groq: qwen/qwen3.8-27b (console.groq.com; fast, low-latency, non-thinking by default)
// - OpenAI: gpt-6-luna (developers.openai.com; active low-latency replacement for deprecated gpt-4o-mini/gpt-4.1-mini and retired gpt-5-mini, supports reasoning_effort="none")
// - OpenRouter: deepseek/deepseek-v4.1-flash (openrouter.ai; low-cost flash tier, supports reasoning.effort="none")
export const AI_PROVIDER_LIST: AiProviderInfo[] = [
  { id: 'groq', label: 'Groq', defaultUrl: 'https://api.groq.com/openai/v1', defaultModel: 'qwen/qwen3.8-27b', keyUrl: 'https://console.groq.com/keys', urlEditable: false },
  { id: 'openai', label: 'OpenAI', defaultUrl: 'https://api.openai.com/v1', defaultModel: 'gpt-6-luna', keyUrl: 'https://platform.openai.com/api-keys', urlEditable: false },
  { id: 'openrouter', label: 'OpenRouter', defaultUrl: 'https://openrouter.ai/api/v1', defaultModel: 'deepseek/deepseek-v4.1-flash', keyUrl: 'https://openrouter.ai/settings/keys', urlEditable: false },
  { id: 'openai_compat', label: 'Custom', defaultUrl: '', defaultModel: '', keyUrl: '', urlEditable: true },
]
