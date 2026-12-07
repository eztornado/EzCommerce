import defaultTheme from './default';
import type { ThemeDefinition, ThemeExtension, ThemeModule } from './types';

/**
 * Registro de temas del storefront (#48).
 *
 * Añadir un tema nuevo = crear `src/themes/<code>/index.tsx` que exporte un
 * `ThemeDefinition` + una entrada aquí (en `EAGER` si debe estar disponible
 * sin chunk extra —el primer render no puede esperar—, en `LAZY` si puede
 * cargar bajo demanda). El canal lo selecciona con la columna `channels.theme`
 * (fallback: «default»).
 */

/** Catálogo estático de temas instalados (lo consume el panel admin). */
export const AVAILABLE_THEMES: { code: string; name: string }[] = [
  { code: 'default', name: 'Default' },
  { code: 'demo', name: 'Demo (React Mantine)' },
];

const EAGER: Record<string, ThemeModule> = {
  default: defaultTheme,
};

const LAZY: Record<string, () => Promise<{ default: ThemeModule }>> = {
  demo: () => import('./demo'),
};

/** Código válido de tema, con fallback a «default» (NULL, vacío o desconocido). */
export function resolveThemeCode(code?: string | null): string {
  return code && (EAGER[code] || LAZY[code]) ? code : 'default';
}

/** Resuelve la definición completa de un tema aplicando su cadena `extends`. */
export async function loadTheme(code: string): Promise<ThemeDefinition> {
  const normalized = resolveThemeCode(code);
  return materialize(normalized, [normalized]);
}

async function materialize(code: string, stack: string[]): Promise<ThemeDefinition> {
  const eager = EAGER[code];
  const source: ThemeModule | undefined = eager ?? (await LAZY[code]?.())?.default;
  if (!source) return defaultTheme;

  const parentCode = 'extends' in source ? source.extends : undefined;
  if (!parentCode || stack.includes(parentCode)) {
    // Un ThemeDefinition completo no declara `extends`; si un ThemeExtension
    // cicla, se usa tal cual (los huecos se quedan sin resolver).
    return source as ThemeDefinition;
  }
  const parent = await materialize(resolveThemeCode(parentCode), [...stack, parentCode]);
  return mergeTheme(parent, source);
}

/**
 * Resolución síncrona cuando toda la cadena de herencia es eager (el tema
 * `default` lo es: el primer render de la tienda no puede esperar un chunk).
 * Devuelve null si el tema (o su padre) es lazy.
 */
export function resolveSync(code?: string | null): ThemeDefinition | null {
  return resolveSyncCode(resolveThemeCode(code), new Set());
}

function resolveSyncCode(code: string, seen: Set<string>): ThemeDefinition | null {
  if (seen.has(code)) return null;
  seen.add(code);
  const source = EAGER[code];
  if (!source) return null;
  const parentCode = 'extends' in source ? source.extends : undefined;
  if (!parentCode) return source as ThemeDefinition;
  const parent = resolveSyncCode(parentCode, seen);
  return parent ? mergeTheme(parent, source) : null;
}

/** Herencia de temas: el hijo (completo o parcial) completa al padre. */
export function mergeTheme(parent: ThemeDefinition, child: ThemeExtension | ThemeDefinition): ThemeDefinition {
  return {
    ...parent,
    ...child,
    Layout: child.Layout ?? parent.Layout,
    components: { ...parent.components, ...child.components },
  };
}
