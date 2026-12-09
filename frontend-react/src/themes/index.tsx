import { useEffect, useState } from 'react';
import RouteSkeleton from '../components/RouteSkeleton';
import { ActiveThemeProvider, useChannelThemeCode } from './context';
import { loadTheme, resolveSync } from './registry';
import type { ThemeDefinition } from './types';

export { AVAILABLE_THEMES } from './registry';
export { useThemeComponents, useActiveTheme, useChannelThemeCode, ActiveThemeProvider } from './context';
export type {
  ThemeDefinition,
  ThemeExtension,
  ThemeModule,
  ThemeComponents,
  ThemeHomeSection,
  ThemeHomeSectionsProps,
  ThemeProductCardProps,
  ThemeProductImageProps,
  ThemeProductListingProps,
  ThemeShopModalProps,
  ThemeStarsProps,
} from './types';

/**
 * Root de las rutas de tienda: resuelve el tema del canal (`channels.theme`,
 * expuesto por /api/core/context, con el último conocido persistido como hint
 * de primer render, #61), lo carga —el tema `default` es eager y renderiza
 * sin chunk extra— y lo provee al árbol vía contexto.
 */
export default function ShopThemeRoot() {
  const code = useChannelThemeCode();
  // El tema default (y cualquier cadena eager) resuelve sync: primer render
  // sin flash ni roundtrip extra (#39). Con un tema lazy del canal (cacheado
  // o no) el primer frame es RouteSkeleton mientras baja su chunk (#61):
  // nunca el tema default.
  const [definition, setDefinition] = useState<ThemeDefinition | null>(() => resolveSync(code));
  const [loadingCode, setLoadingCode] = useState<string | null>(null);

  useEffect(() => {
    const sync = resolveSync(code);
    if (sync) {
      setDefinition(sync);
      setLoadingCode(null);
      return;
    }
    // Tema lazy (p. ej. demo): se carga su chunk y se aplica al terminar. Si
    // falla (chunk roto, tema con error), se cae al default para no dejar la
    // tienda en blanco; el catch final garantiza que la tienda nunca se
    // quede en RouteSkeleton aunque también falle el fallback.
    setLoadingCode(code);
    let alive = true;
    loadTheme(code)
      .catch((error) => {
        console.error(`[themes] No se pudo cargar el tema "${code}", fallback a default:`, error);
        return loadTheme('default');
      })
      .then((loaded) => {
        if (!alive) return;
        setDefinition(loaded);
        setLoadingCode(null);
      })
      .catch((error) => {
        console.error(`[themes] No se pudo cargar el tema "${code}" ni el default:`, error);
        if (!alive) return;
        setDefinition(resolveSync('default'));
        setLoadingCode(null);
      });
    return () => {
      alive = false;
    };
  }, [code]);

  if (!definition || (loadingCode && loadingCode !== definition.code)) {
    return <RouteSkeleton />;
  }

  return (
    <ActiveThemeProvider definition={definition}>
      <definition.Layout />
    </ActiveThemeProvider>
  );
}
