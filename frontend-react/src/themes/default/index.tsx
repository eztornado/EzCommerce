import type { ThemeDefinition } from '../types';
import ShopLayout from './layout';
import ProductCard from './product-card';
import ProductListing from './product-listing';
import ProductImage from './product-image';
import ShopModal from './shop-modal';
import Stars from './stars';
import HomeSections from './home-sections';

/**
 * Tema «default»: el diseño actual de la tienda (port Bagisto), con su CSS
 * global (bagisto.css, contrato #38: reset + base compartida con el panel).
 *
 * No usa componentes Mantine (el storefront no carga @mantine/core en el
 * bundle inicial, #39/#40). Los temas basados en Mantine montan su propio
 * `MantineProvider` dentro de su Layout y se registran LAZY.
 */
const defaultTheme: ThemeDefinition = {
  code: 'default',
  name: 'Default',
  Layout: ShopLayout,
  components: {
    ProductCard,
    ProductListing,
    Stars,
    ProductImage,
    ShopModal,
    HomeSections,
  },
};

export default defaultTheme;
