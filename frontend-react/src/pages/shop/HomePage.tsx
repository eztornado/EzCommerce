import { useEffect, useState } from 'react';
import { api } from '../../api/client';
import { shopQuery } from '../../store';
import { useShopReload } from '../../lib/hooks';
import { useThemeComponents } from '../../themes';
import type { ThemeHomeSection } from '../../themes/types';

export default function HomePage() {
  const reload = useShopReload();
  const { HomeSections } = useThemeComponents();
  const [sections, setSections] = useState<ThemeHomeSection[]>([]);
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    let cancelled = false;
    api
      .get(`core/home${shopQuery()}`)
      .then((data) => {
        if (!cancelled) setSections(Array.isArray(data) ? data : []);
      })
      .catch(() => {
        if (!cancelled) setSections([]);
      })
      .finally(() => {
        if (!cancelled) setLoaded(true);
      });
    return () => {
      cancelled = true;
    };
  }, [reload]);

  return <HomeSections sections={sections} loading={!loaded} />;
}
