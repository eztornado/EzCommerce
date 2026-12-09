import { createContext, useContext, useMemo, type ReactNode } from 'react';
import { channelThemeHint, useShop } from '../store';
import { resolveThemeCode } from './registry';
import type { ThemeComponents, ThemeDefinition } from './types';

interface ThemeContextValue {
  definition: ThemeDefinition;
  components: ThemeComponents;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

/**
 * Proveedor del tema activo. `ShopThemeRoot` lo monta alrededor del `Layout`
 * del tema; los componentes de tema resuelven slots por contexto para que las
 * sobreescrituras se propaguen por composición (p. ej. el listado por defecto
 * renderiza la tarjeta del tema activo, no la suya).
 */
export function ActiveThemeProvider({ definition, children }: { definition: ThemeDefinition; children: ReactNode }) {
  const value = useMemo<ThemeContextValue>(() => ({ definition, components: definition.components }), [definition]);
  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}

function useTheme(): ThemeContextValue {
  const value = useContext(ThemeContext);
  if (!value) {
    throw new Error('useThemeComponents() debe usarse dentro del árbol de tema de la tienda (ShopThemeRoot).');
  }
  return value;
}

/** Slots del tema activo (herencia ya resuelta). */
export function useThemeComponents(): ThemeComponents {
  return useTheme().components;
}

/** Definición completa del tema activo (código, nombre, mantineTheme…). */
export function useActiveTheme(): ThemeDefinition {
  return useTheme().definition;
}

/** Código de tema pedido por el canal, normalizado con fallback a «default».
 *  Antes de que responda /core/context se usa el último tema conocido (#61,
 *  cacheado en localStorage), para que el primer render no pinte el tema
 *  default en canales con otro tema. Con contexto cargado manda el contexto
 *  (theme null = default), y la visita siguiente repuebla la caché. */
export function useChannelThemeCode(): string {
  const raw = useShop((state) => (state.context ? state.context.channel?.theme : channelThemeHint));
  return resolveThemeCode(raw);
}
