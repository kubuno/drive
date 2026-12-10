import { useQuery } from '@tanstack/react-query'
import { FlaskConical } from 'lucide-react'
import { api } from '@kubuno/sdk'

/**
 * Demo mode, as reported by the drive server (`GET /drive/demo`). The server is
 * the source of truth: the core hands it `KUBUNO_DEMO_MODE` when the whole
 * instance is a public demo. Importing from a URL and remote storages are then
 * refused, so their controls are hidden.
 */
let cached = false
let requested = false

/** Loads the flag once (idempotent); a failure is retried on the next call. */
export function loadDriveDemo(): void {
  if (requested) return
  requested = true
  api.get<{ demo?: boolean }>('/drive/demo')
    .then(r => { cached = r.data?.demo === true })
    .catch(() => { requested = false })
}

/** Synchronous read for code that cannot use hooks (menus built on open). */
export function isDriveDemo(): boolean {
  loadDriveDemo()
  return cached
}

export function useDriveDemo(): boolean {
  const { data } = useQuery({
    queryKey: ['drive-module-info'],
    queryFn: () => api.get<{ demo?: boolean }>('/drive/demo').then(r => r.data),
    staleTime: Infinity,
  })
  return data?.demo === true
}

/** Short explanation shown where an external connection would normally be offered. */
export function DemoNotice({ children }: { children: React.ReactNode }) {
  return (
    <div className="flex items-start gap-2 rounded-lg border border-primary/30 bg-primary/5 px-3 py-2 text-sm text-text-secondary">
      <FlaskConical size={16} className="mt-0.5 flex-shrink-0 text-primary" />
      <p className="text-xs leading-relaxed">{children}</p>
    </div>
  )
}
