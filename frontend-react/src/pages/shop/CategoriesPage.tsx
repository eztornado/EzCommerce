import { useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import { api } from '../../api/client';
import { shopQuery } from '../../store';
import { useShopReload } from '../../lib/hooks';
import { fallbackImage } from '../../lib/cart';
import { mediaUrl } from '../../lib/format';
import { t } from '../../i18n';
import type { Category } from '../../types';

/** Poda el árbol (review PR #73): un nodo es visible si tiene nombre en el
    locale activo o si alguna de sus descendientes lo tiene (#42); una rama
    sin ningún nombre visible se descarta. Devuelve null si la rama entera
    carece de categorías pintables. */
function prune(category: Category): Category | null {
  const children = (category.children ?? [])
    .map(prune)
    .filter((child): child is Category => child !== null);
  if (!category.name && children.length === 0) return null;
  return { ...category, children };
}

/** Descendientes con nombre de una rama ya podada, en cualquier profundidad
    y en orden depth-first (review PR #73: `tree_from` anida hijos en todos
    los niveles y una página de «todas las categorías» no puede truncar
    niveles; se aplanan como chips tras el botón de la raíz). */
function namedDescendants(category: Category): Category[] {
  return (category.children ?? []).flatMap((child) => [child, ...namedDescendants(child)]);
}

/** Pantalla /categories (#72): vistazo rápido de todas las categorías de la
    tienda como botones. El árbol visible lo aporta `GET /api/categories/tree`
    (status=1, localizado por el canal). */
export default function CategoriesPage() {
  const reload = useShopReload();
  const [categories, setCategories] = useState<Category[]>([]);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    setLoading(true);
    api
      .get(`categories/tree${shopQuery()}`)
      .then((data) => setCategories(Array.isArray(data) ? data : []))
      .catch(() => setCategories([]))
      .finally(() => setLoading(false));
  }, [reload]);

  // Criterio ya usado en los listados (#42): una categoría sin traducción del
  // nombre en el locale activo no pinta botón propio; una rama se conserva si
  // tiene algún descendiente con nombre (reviews PR #73), y el contador y los
  // chips cubren toda la profundidad del árbol.
  const visible = categories
    .map(prune)
    .filter((category): category is Category => category !== null);
  const total = visible.reduce(
    (sum, category) => sum + (category.name ? 1 : 0) + namedDescendants(category).filter((child) => child.name).length,
    0,
  );

  return (
    <div className="shop-container shop-categories" aria-busy={loading}>
      <div className="listing-head">
        <div>
          <span className="listing-eyebrow">{t('Catalog')}</span>
          <h1 className="shop-heading">{t('All categories')}</h1>
          <p className="shop-muted" style={{ margin: '10px 0 0' }}>
            {t('Browse every category of the store at a glance.')}
          </p>
        </div>
        {!loading && total > 0 && <span className="listing-count">{t('{count} categories', { count: total })}</span>}
      </div>

      {loading ? (
        <div className="shop-cat-group" aria-hidden="true">
          <div className="shop-cat-chips">
            {[120, 150, 96, 170, 110, 132, 88].map((width, index) => (
              <span className="shop-cat-skeleton" key={index} style={{ width }} />
            ))}
          </div>
        </div>
      ) : visible.length === 0 ? (
        <div className="listing-empty">
          <h2 className="shop-subheading">{t('No categories yet.')}</h2>
          <p className="shop-muted">{t('Once the store has categories they will show up here.')}</p>
        </div>
      ) : (
        visible.map((category) => {
          const chips = namedDescendants(category).filter((child) => child.name);
          return (
            <section className="shop-cat-group" key={category.id}>
              <div className="shop-cat-row">
                {category.name && (
                  <Link to={`/category/${category.id}`} className="shop-cat-parent">
                    <img src={mediaUrl(category.banner_url) || fallbackImage} alt="" loading="lazy" />
                    <span>{category.name}</span>
                  </Link>
                )}
                {chips.length > 0 && (
                  <div className="shop-cat-chips">
                    {chips.map((child) => (
                      <Link key={child.id} to={`/category/${child.id}`} className="shop-cat-chip">
                        {child.name}
                      </Link>
                    ))}
                  </div>
                )}
              </div>
            </section>
          );
        })
      )}
    </div>
  );
}
