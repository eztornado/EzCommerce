import { useEffect, useState } from 'react';
import { Link, NavLink, Outlet } from 'react-router-dom';
import {
  AppShell,
  Badge,
  Button,
  Card,
  Container,
  Group,
  Image,
  MantineProvider,
  Rating,
  Text,
  TextInput,
  Title,
  UnstyledButton,
  createTheme,
} from '@mantine/core';
import { IconSearch, IconShoppingBag } from '@tabler/icons-react';
import { api } from '../../api/client';
import { mediaUrl, stripHtml } from '../../lib/format';
import { useCart, useShop, shopQuery } from '../../store';
import { t } from '../../i18n';
import type { Category } from '../../types';
import type { ThemeExtension, ThemeProductCardProps, ThemeStarsProps } from '../types';
import '@mantine/core/styles.css';
import './demo.css';

/**
 * Tema «demo» (#48): ejemplo de tema propio estructurado en React Mantine.
 *
 * Demuestra el contrato completo:
 *  - `Layout` propio montando `MantineProvider` + `AppShell` (los temas que
 *    usan Mantine son responsables de su provider; el sistema no impone uno).
 *  - Slots sobreescritos (`ProductCard`, `Stars` con `Rating`) y slots
 *    heredados del default (`ProductListing`, `HomeSections`…) que, por
 *    composición vía contexto, renderizan las piezas sobreescritas.
 *  - `extends: 'default'`: solo declara lo que cambia.
 *
 * Está registrado como LAZY: su chunk (y @mantine/core) solo baja si el canal
 * tiene este tema activo.
 */

const demoMantine = createTheme({
  primaryColor: 'teal',
  primaryShade: 8,
  defaultRadius: 'md',
  fontFamily: 'Inter, ui-sans-serif, system-ui, sans-serif',
  headings: { fontFamily: 'Inter, ui-sans-serif, system-ui, sans-serif', fontWeight: '700' },
});

function DemoProductCard({ product, className, list }: ThemeProductCardProps) {
  const href = `/product/${product.url_key ?? product.id}`;
  const rating = product.ratings?.average ?? 0;
  const image = product.base_image ?? product.images?.[0] ?? null;
  const media = (
    <Card.Section>
      <Image src={mediaUrl(image?.url)} alt={product.name ?? t('Product')} fit="contain" h={list ? 180 : 220} p="md" />
    </Card.Section>
  );

  if (list) {
    return (
      <Card shadow="sm" padding="lg" radius="md" withBorder className={className} style={{ display: 'flex', gap: 24 }}>
        <div style={{ width: 220, flexShrink: 0 }}>{media}</div>
        <div style={{ flex: 1, minWidth: 0 }}>
          <Link to={href}>
            <Title order={3} size="h4">{product.name ?? product.sku}</Title>
          </Link>
          <Group gap="xs" mt={6}>
            <DemoStars value={rating} />
            <Text size="sm" c="dimmed">{product.formatted_price}</Text>
          </Group>
          <Text size="sm" c="dimmed" mt="sm" lineClamp={3}>{stripHtml(product.short_description)}</Text>
          <Button component={Link} to={href} size="compact-md" mt="md" leftSection={<IconShoppingBag size={15} />}>
            {t('View product')}
          </Button>
        </div>
      </Card>
    );
  }

  return (
    <Card shadow="sm" padding="lg" radius="md" withBorder className={className} style={{ display: 'flex', flexDirection: 'column' }}>
      <div style={{ position: 'relative' }}>
        {media}
        {product.on_sale && (
          <Badge color="red" style={{ position: 'absolute', top: 10, right: 10 }}>{t('Sale')}</Badge>
        )}
        {!product.on_sale && product.is_new && (
          <Badge color="teal" style={{ position: 'absolute', top: 10, right: 10 }}>{t('New')}</Badge>
        )}
      </div>
      <Link to={href} style={{ flex: 1 }}>
        <Title order={3} size="h4" mt="sm" lineClamp={2}>{product.name ?? product.sku ?? t('Unnamed product')}</Title>
      </Link>
      <Group justify="space-between" mt="xs" wrap="nowrap">
        <Text fw={600}>{product.formatted_price}</Text>
        <DemoStars value={rating} size={11} />
      </Group>
      <Button
        component={Link}
        to={href}
        fullWidth
        mt="sm"
        size="compact-md"
        variant="light"
        leftSection={<IconShoppingBag size={15} />}
      >
        {product.type === 'configurable' ? t('Choose options') : t('Add to cart')}
      </Button>
    </Card>
  );
}

function DemoStars({ value = 0, size }: ThemeStarsProps) {
  return (
    <Rating
      value={value}
      readOnly
      size={typeof size === 'number' && size >= 14 ? 'md' : 'xs'}
      aria-label={`${value} out of 5`}
    />
  );
}

function DemoLayout() {
  const { context, brand } = useShop();
  const cartCount = useCart((state) => state.count);
  const brandName = context?.channel?.name || brand?.name || 'EzCommerce';
  const brandLogo = context?.channel?.logo || brand?.logo || null;
  const [categories, setCategories] = useState<Category[]>([]);

  useEffect(() => {
    api
      .get(`categories/tree${shopQuery()}`)
      .then((data) => setCategories(Array.isArray(data) ? data : []))
      .catch(() => setCategories([]));
  }, []);

  return (
    <MantineProvider theme={demoMantine} forceColorScheme="light">
      {/* Footer estático (no AppShell.Footer, que es fijo y se come el
          viewport en una tienda). */}
      <AppShell header={{ height: 64 }} padding="xl" className="demo-theme">
        <AppShell.Header withBorder style={{ boxShadow: 'var(--mantine-shadow-sm)' }}>
          <Container size="xl" h="100%" style={{ display: 'flex', alignItems: 'center', gap: 24 }}>
            <Link to="/" style={{ display: 'inline-flex', alignItems: 'center' }}>
              {brandLogo ? (
                <Image src={mediaUrl(brandLogo)} alt={brandName} h={30} fit="contain" />
              ) : (
                <Title order={2} size="h3">{brandName}</Title>
              )}
            </Link>
            <Group gap="md" visibleFrom="sm">
              <NavLink to="/" className="demo-nav-link">{t('Home')}</NavLink>
              <NavLink to="/categories" className="demo-nav-link">{t('Categories')}</NavLink>
              {categories.slice(0, 5).map((category) => (
                <NavLink key={category.id} to={`/category/${category.id}`} className="demo-nav-link">
                  {category.name}
                </NavLink>
              ))}
            </Group>
            <div style={{ flex: 1 }} />
            <TextInput
              placeholder={t('Search products...')}
              aria-label={t('Search products')}
              leftSection={<IconSearch size={16} />}
              style={{ flex: 1, maxWidth: 260 }}
              onKeyDown={(event) => {
                if (event.key !== 'Enter') return;
                const value = (event.target as HTMLInputElement).value.trim();
                if (value) window.location.assign(`/search?q=${encodeURIComponent(value)}`);
              }}
            />
            <Button
              component={Link}
              to="/cart"
              variant="default"
              size="compact-md"
              leftSection={<IconShoppingBag size={16} />}
            >
              {cartCount > 0 ? `${cartCount}` : t('Cart')}
            </Button>
          </Container>
        </AppShell.Header>

        <AppShell.Main>
          {/* El boundary/suspense de las rutas vive en ShopThemeRoot; el tema
              solo pinta su chrome alrededor del Outlet. */}
          <Outlet />
        </AppShell.Main>
      </AppShell>

      <footer className="demo-footer">
        <Container size="xl" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
          <Text size="sm" c="dimmed">
            {t('© {year} EzCommerce. All rights reserved.', { year: new Date().getFullYear() })}
          </Text>
          <Group gap="lg">
            <UnstyledButton component={Link} to="/account">{t('My account')}</UnstyledButton>
            <UnstyledButton component={Link} to="/products">{t('All products')}</UnstyledButton>
            <UnstyledButton component={Link} to="/categories">{t('All categories')}</UnstyledButton>
          </Group>
          <Text size="sm" c="dimmed" style={{ opacity: 0.7 }}>Tema demo · React Mantine</Text>
        </Container>
      </footer>
    </MantineProvider>
  );
}

/** Solo declara lo que cambia: el registro completa el resto desde «default». */
const demoTheme: ThemeExtension = {
  code: 'demo',
  name: 'Demo (React Mantine)',
  extends: 'default',
  Layout: DemoLayout,
  components: {
    ProductCard: DemoProductCard,
    Stars: DemoStars,
  },
};

export default demoTheme;
