import { type ModuleLink } from '@/wayfinder/pages';
import { type ReactNode } from 'react';

// The bar for switching between the app's modules, which the layout shows while at least one is switched on. The
// starter kit has none; an app that wants one returns it from this file and nothing else changes.
export const moduleBar: ((modules: ModuleLink[]) => ReactNode) | null = null;
