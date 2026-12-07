import type { ComponentType, ReactNode } from 'react';
import type { ProductCard as ProductCardModel, ProductImageModel } from '../types';

/**
 * Contrato de temas del storefront (#48).
 *
 * Un tema es una carpeta en `src/themes/<code>/` con un `index.tsx` que
 * exporta por defecto un `ThemeDefinition` y una línea en el registro
 * (`src/themes/index.tsx`). Las páginas de la tienda no importan componentes
 * directamente: consumen los slots vía `useThemeComponents()`, de modo que un
 * tema puede sobreescribir un slot y todos los componentes heredados que lo
 * usan (p. ej. el listado por defecto renderizando la tarjeta del tema activo)
 * lo recogen automáticamente en render.
 *
 * Mantine: el sistema NO envuelve la tienda en un MantineProvider (el tema
 * `default` es CSS propio y no carga Mantine, ver #39/#40). Cada tema que use
 * Mantine montará su propio `MantineProvider` (con su propio `createTheme`)
 * dentro de su `Layout` y se registrará LAZY, para que @mantine/core solo
 * descargue si el canal tiene ese tema activo.
 */

export interface ThemeProductCardProps {
  product: ProductCardModel;
  className?: string;
  list?: boolean;
}

export interface ThemeProductListingProps {
  title: string;
  description?: string | null;
  categoryId?: number;
  search?: string;
  eyebrow?: string;
}

export interface ThemeStarsProps {
  value?: number;
  size?: number;
}

export interface ThemeProductImageProps {
  image?: ProductImageModel | null;
  alt?: string;
  sizes?: string;
  className?: string;
  loading?: 'lazy' | 'eager';
  decoding?: 'async' | 'sync' | 'auto';
  fetchPriority?: 'high' | 'low' | 'auto';
}

export interface ThemeShopModalProps {
  open: boolean;
  onClose: () => void;
  title?: string;
  size?: 'md' | 'lg';
  children: ReactNode;
}

export interface ThemeHomeSection {
  id: number;
  type: string;
  name?: string | null;
  options?: any;
}

export interface ThemeHomeSectionsProps {
  sections: ThemeHomeSection[];
  loading: boolean;
}

/** Slots que consumen las páginas de la tienda vía `useThemeComponents()`. */
export interface ThemeComponents {
  ProductCard: ComponentType<ThemeProductCardProps>;
  ProductListing: ComponentType<ThemeProductListingProps>;
  Stars: ComponentType<ThemeStarsProps>;
  ProductImage: ComponentType<ThemeProductImageProps>;
  ShopModal: ComponentType<ThemeShopModalProps>;
  HomeSections: ComponentType<ThemeHomeSectionsProps>;
}

export interface ThemeDefinition {
  /** Coincide con `channels.theme` (y con el código de la carpeta). */
  code: string;
  name: string;
  /** Chrome completo de la tienda (topbar/header/nav/footer). Debe renderizar el `<Outlet />` de la ruta. */
  Layout: ComponentType;
  components: ThemeComponents;
}

/**
 * Tema derivado: declara solo lo que cambia respecto a su tema padre
 * (`extends`). El registro combina ambos en un `ThemeDefinition` completo.
 */
export type ThemeExtension = {
  code: string;
  name: string;
  extends: string;
} & Partial<Pick<ThemeDefinition, 'Layout'>> & {
  components: Partial<ThemeComponents>;
};

/** Lo que exporta el `index.tsx` de un tema. */
export type ThemeModule = ThemeDefinition | ThemeExtension;
