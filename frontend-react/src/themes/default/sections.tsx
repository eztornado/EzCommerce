import { useEffect, useRef, useState } from 'react';
import { Link } from 'react-router-dom';
import { IconArrowLeft, IconArrowRight, IconCreditCard, IconHeadphones, IconRefresh, IconTruck } from '@tabler/icons-react';
import { api } from '../../api/client';
import { shopQuery } from '../../store';
import { mediaUrl } from '../../lib/format';
import { fallbackImage } from '../../lib/cart';
import { useShopReload } from '../../lib/hooks';
import { t } from '../../i18n';
import { useThemeComponents } from '../context';
import ProductImage from './product-image';
import type { Category, ProductCard as ProductCardModel } from '../../types';

export function SectionHead({ title, href, linkLabel = 'View all' }: { title: string; href?: string; linkLabel?: string }) {
  const trackRef = useRef<HTMLDivElement>(null);
  const scroll = (direction: number) => {
    const node = trackRef.current;
    if (!node) return;
    node.scrollBy({ left: direction * (node.clientWidth * 0.8), behavior: 'smooth' });
  };
  return (
    <div className="shop-section-head">
      <h2 className="shop-heading">{t(title)}</h2>
      <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
        {href && (
          <Link to={href} className="shop-link" style={{ fontSize: 14 }}>
            {t(linkLabel)} →
          </Link>
        )}
        <CarouselArrows onPrev={() => scroll(-1)} onNext={() => scroll(1)} />
      </div>
    </div>
  );
}

export function CarouselArrows({ onPrev, onNext }: { onPrev: () => void; onNext: () => void }) {
  return (
    <div style={{ display: 'flex', gap: 8 }}>
      <button type="button" className="shop-carousel-arrow" onClick={onPrev} aria-label={t('Previous')}>
        <IconArrowLeft size={18} />
      </button>
      <button type="button" className="shop-carousel-arrow" onClick={onNext} aria-label={t('Next')}>
        <IconArrowRight size={18} />
      </button>
    </div>
  );
}

export function useTrackScroll() {
  const ref = useRef<HTMLDivElement>(null);
  const scroll = (direction: number) => {
    const node = ref.current;
    if (!node) return;
    node.scrollBy({ left: direction * (node.clientWidth * 0.8), behavior: 'smooth' });
  };
  return { ref, scroll };
}

export function CarouselSkeleton({
  title,
  variant = 'product',
}: {
  title?: string;
  variant?: 'product' | 'category';
}) {
  return (
    <section className="shop-section" aria-hidden="true">
      <div className="shop-container">
        <div className="shop-section-head">
          <h2 className="shop-heading">{title ?? '\u00a0'}</h2>
        </div>
        <div className="shop-carousel-track">
          {Array.from({ length: 4 }).map((_, index) => (
            <div className="shop-carousel-item" key={index}>
              <div className={`shop-skeleton-media${variant === 'category' ? ' category' : ''}`} />
              <div className="shop-skeleton-line" />
              <div className="shop-skeleton-line short" />
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}

export function HeroSkeleton() {
  return <div className="shop-hero-skeleton" aria-hidden="true" />;
}

export function PromoSkeleton() {
  return (
    <section className="shop-section" aria-hidden="true">
      <div className="shop-container">
        <div className="promo-skeleton" />
      </div>
    </section>
  );
}

export function ProductCarousel({ title, params, href }: { title: string; params?: Record<string, string | number>; href?: string }) {
  const reload = useShopReload();
  // Slot por contexto: el carrusel por defecto renderiza la tarjeta del tema
  // activo (#48).
  const { ProductCard } = useThemeComponents();
  const [products, setProducts] = useState<ProductCardModel[]>([]);
  const [loading, setLoading] = useState(true);
  const { ref, scroll } = useTrackScroll();

  useEffect(() => {
    setLoading(true);
    api
      .get(`products${shopQuery({ per_page: 8, ...params })}`)
      .then((data) => {
        const list: ProductCardModel[] = data?.data ?? (Array.isArray(data) ? data : []);
        setProducts(list.filter((product) => product?.name));
      })
      .catch(() => setProducts([]))
      .finally(() => setLoading(false));
  }, [reload, JSON.stringify(params)]);

  if (!products.length) {
    return loading ? <CarouselSkeleton title={t(title)} /> : null;
  }

  return (
    <section className="shop-section">
      <div className="shop-container">
        <div className="shop-section-head">
          <h2 className="shop-heading">{t(title)}</h2>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            {href && (
              <Link to={href} className="shop-link" style={{ fontSize: 14 }}>
                {t('View all')} →
              </Link>
            )}
            <CarouselArrows onPrev={() => scroll(-1)} onNext={() => scroll(1)} />
          </div>
        </div>
        <div className="shop-carousel-track" ref={ref}>
          {products.map((product) => (
            <div className="shop-carousel-item" key={product.id}>
              <ProductCard product={product} />
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}

export function CategoryCarousel({ title, limit = 8 }: { title: string; limit?: number }) {
  const reload = useShopReload();
  const [categories, setCategories] = useState<Category[]>([]);
  const [loading, setLoading] = useState(true);
  const { ref, scroll } = useTrackScroll();

  useEffect(() => {
    setLoading(true);
    api
      .get(`categories${shopQuery({ per_page: limit })}`)
      .then((data) => setCategories(data?.data ?? (Array.isArray(data) ? data : [])))
      .catch(() => setCategories([]))
      .finally(() => setLoading(false));
  }, [reload, limit]);

  if (!categories.length) {
    return loading ? <CarouselSkeleton title={t(title)} variant="category" /> : null;
  }

  return (
    <section className="shop-section">
      <div className="shop-container">
        <div className="shop-section-head">
          <h2 className="shop-heading">{t(title)}</h2>
          <CarouselArrows onPrev={() => scroll(-1)} onNext={() => scroll(1)} />
        </div>
        <div className="shop-carousel-track" ref={ref}>
          {categories.map((category) => (
            <Link to={`/category/${category.id}`} className="shop-carousel-item category-tile" key={category.id}>
              <div className="category-tile-media">
                <img src={mediaUrl(category.banner_url) || fallbackImage} alt={category.name ?? t('Category')} loading="lazy" />
              </div>
              <h3 className="category-tile-title">{category.name}</h3>
              <span className="shop-muted" style={{ fontSize: 13 }}>
                {t('Shop now')} →
              </span>
            </Link>
          ))}
        </div>
      </div>
    </section>
  );
}

export function HeroCarousel({ slides }: { slides: any[] }) {
  const [active, setActive] = useState(0);
  useEffect(() => {
    if (slides.length < 2) return;
    const timer = window.setInterval(() => setActive((current) => (current + 1) % slides.length), 6000);
    return () => window.clearInterval(timer);
  }, [slides.length]);

  if (!slides.length) return null;

  return (
    <section className="shop-hero" aria-label={t('Featured collections')}>
      {slides.map((slide, index) => (
        <div className="shop-hero-slide" data-active={index === active} key={index} aria-hidden={index !== active}>
          <ProductImage
            image={slide.image_data ?? (slide.image ? { url: slide.image, alt: slide.title } : null)}
            alt={slide.title ?? t('Collection')}
            sizes="100vw"
            loading={index === 0 ? 'eager' : 'lazy'}
            fetchPriority={index === 0 ? 'high' : 'auto'}
          />
          <div className="shop-hero-overlay" />
          <div className="shop-container" style={{ height: '100%' }}>
            <div className="shop-hero-content">
              <span className="shop-hero-eyebrow">{t('EzCommerce · New season')}</span>
              <h1 className="shop-hero-title">{slide.title ? t(slide.title) : ''}</h1>
              <p className="shop-hero-subtitle">{slide.subtitle ? t(slide.subtitle) : ''}</p>
              {index === active && (
                <Link
                  to={slide.link ?? slide.button?.link ?? '/products'}
                  className="shop-primary-button"
                  style={{ background: '#fff', color: '#060C3B', borderColor: '#fff' }}
                >
                  {slide.button?.title ? t(slide.button.title) : t('Shop now')}
                </Link>
              )}
            </div>
          </div>
        </div>
      ))}
      <div className="shop-hero-dots">
        {slides.map((_, index) => (
          <button
            key={index}
            type="button"
            className="shop-hero-dot"
            data-active={index === active}
            aria-label={t('Go to slide {number}', { number: index + 1 })}
            onClick={() => setActive(index)}
          />
        ))}
      </div>
    </section>
  );
}

export function PromoBanner({ options }: { options: any }) {
  return (
    <section className="shop-section">
      <div className="shop-container">
        <div className="promo-banner" style={options?.image ? { backgroundImage: `url(${mediaUrl(options.image)})` } : undefined}>
          <div className="promo-banner-content">
            <span className="shop-hero-eyebrow" style={{ color: '#c2a26b' }}>
              {t('Limited time')}
            </span>
            <h2 className="shop-heading" style={{ fontSize: 40 }}>
              {options?.title ? t(options.title) : ''}
            </h2>
            <p style={{ fontSize: 16, margin: '12px 0 22px', color: 'rgba(255,255,255,0.86)' }}>
              {options?.subtitle ? t(options.subtitle) : ''}
            </p>
            {options?.button?.link && (
              <Link to={options.button.link} className="shop-primary-button">
                {options.button.title ? t(options.button.title) : t('Shop now')}
              </Link>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}

export function ServicesStrip() {
  const items = [
    { icon: <IconTruck size={22} />, title: t('Free Shipping'), text: t('On orders over €100') },
    { icon: <IconRefresh size={22} />, title: t('Easy Returns'), text: t('30-day return policy') },
    { icon: <IconCreditCard size={22} />, title: t('Secure Payment'), text: t('Protected checkout') },
    { icon: <IconHeadphones size={22} />, title: t('24/7 Support'), text: t('We are here to help') },
  ];
  return (
    <div className="shop-container">
      <div className="shop-services">
        {items.map((item) => (
          <div className="shop-service" key={item.title}>
            <span className="shop-service-icon">{item.icon}</span>
            <div>
              <p className="shop-subheading" style={{ fontSize: 14 }}>
                {item.title}
              </p>
              <p className="shop-muted" style={{ fontSize: 12, margin: '3px 0 0' }}>
                {item.text}
              </p>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
