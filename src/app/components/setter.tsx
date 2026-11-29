"use client";
import { invoke } from '@tauri-apps/api/core';
import { useState, useEffect, useRef } from 'react';
import { RotateCcw } from 'lucide-react';

interface ParameterConfig { name: string; label: string; param_type: ParameterType; min: number; max: number; default: number; step: number; }
interface ParameterType { type: string; [key: string]: any; }
interface PresetMetadata { name: string; display_name: string; description: string; parameters: ParameterConfig[]; }
interface ParameterValue { type: string; value: number | { r: number; g: number; b: number }; }
interface PresetConfig { name: string; parameters: { [key: string]: ParameterValue }; }

type RgbColor = { r: number; g: number; b: number };
type PresetParamsMap = Record<string, Record<string, any>>;

const LS_PRESET_KEY = 'loq.currentPreset';
const LS_PRESET_PARAMS_KEY = 'loq.presetParamsByName';
const DEFAULT_COLOR: RgbColor = { r: 255, g: 255, b: 255 };

function isValidRgbColor(val: unknown): val is RgbColor {
  if (!val || typeof val !== 'object') return false;
  const maybe = val as Partial<RgbColor>;
  return (
    typeof maybe.r === 'number' &&
    typeof maybe.g === 'number' &&
    typeof maybe.b === 'number'
  );
}

function getDefaultParamsForPreset(preset: PresetMetadata): Record<string, any> {
  const defaults: Record<string, any> = {};
  preset.parameters.forEach((param) => {
    if (param.param_type.type === 'Float') {
      defaults[param.name] = param.default;
    } else if (param.param_type.type === 'Color') {
      const colorData = param.param_type as Partial<RgbColor>;
      defaults[param.name] = {
        r: typeof colorData.r === 'number' ? colorData.r : DEFAULT_COLOR.r,
        g: typeof colorData.g === 'number' ? colorData.g : DEFAULT_COLOR.g,
        b: typeof colorData.b === 'number' ? colorData.b : DEFAULT_COLOR.b,
      };
    }
  });
  return defaults;
}

function mergePresetParams(preset: PresetMetadata, saved?: Record<string, any>): Record<string, any> {
  const merged = getDefaultParamsForPreset(preset);
  if (!saved || typeof saved !== 'object') return merged;

  preset.parameters.forEach((param) => {
    const val = saved[param.name];
    if (val === undefined || val === null) return;
    if (param.param_type.type === 'Float' && typeof val === 'number' && !Number.isNaN(val)) {
      merged[param.name] = val;
    } else if (param.param_type.type === 'Color' && isValidRgbColor(val)) {
      merged[param.name] = { r: val.r, g: val.g, b: val.b };
    }
  });

  return merged;
}

function readSavedPresetParamsMap(): PresetParamsMap {
  if (typeof window === 'undefined') return {};
  try {
    const raw = localStorage.getItem(LS_PRESET_PARAMS_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === 'object' ? parsed : {};
  } catch (err) {
    console.warn('Failed to read saved preset parameters from localStorage:', err);
    return {};
  }
}

function writeSavedPresetParams(presetName: string, values: Record<string, any>) {
  if (typeof window === 'undefined' || !presetName) return;
  try {
    const map = readSavedPresetParamsMap();
    map[presetName] = values;
    localStorage.setItem(LS_PRESET_PARAMS_KEY, JSON.stringify(map));
  } catch (err) {
    console.warn('Failed to write preset parameters to localStorage:', err);
  }
}

function buildPresetPayload(preset: PresetMetadata, values: Record<string, any>): PresetConfig['parameters'] {
  const parameters: PresetConfig['parameters'] = {};
  preset.parameters.forEach((param) => {
    const val = values[param.name];
    if (param.param_type.type === 'Float' && typeof val === 'number') {
      parameters[param.name] = { type: 'Float', value: val };
    } else if (param.param_type.type === 'Color' && isValidRgbColor(val)) {
      parameters[param.name] = { type: 'Color', value: { r: val.r, g: val.g, b: val.b } };
    }
  });
  return parameters;
}

export default function PresetControls() {
  const [presets, setPresets] = useState<PresetMetadata[]>([]);
  const [currentPreset, setCurrentPreset] = useState<string>('');
  const [parameterValues, setParameterValues] = useState<{ [key: string]: any }>({});
  const [loading, setLoading] = useState(true);

  useEffect(() => { loadPresets(); }, []);

  const loadPresets = async () => {
    try {
      const presetData: PresetMetadata[] = await invoke('get_preset_metadata');
      setPresets(presetData);
      setLoading(false);
    } catch (error) {
      console.error('Failed to load presets:', error);
      setLoading(false);
    }
  };

  // Restore saved preset + its per-preset parameter values once metadata is available
  useEffect(() => {
    if (!presets || presets.length === 0) return;

    (async () => {
      if (typeof window === 'undefined') return;
      try {
        const savedPreset = localStorage.getItem(LS_PRESET_KEY);
        const found = savedPreset ? presets.find(p => p.name === savedPreset) : undefined;
        const fallback = presets.find(p => p.name === 'staticColor') ?? presets[0];
        const target = found ?? fallback;
        if (target) {
          await selectPreset(target.name);
        }
      } catch (err) {
        console.warn('Failed to restore saved preset from localStorage', err);
      }
    })();
  }, [presets]);

  // Persist current preset + per-preset parameter values (debounced to avoid floods while dragging)
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    if (typeof window === 'undefined' || !currentPreset) return;
    if (saveTimer.current) clearTimeout(saveTimer.current);
    saveTimer.current = setTimeout(() => {
      try {
        localStorage.setItem(LS_PRESET_KEY, currentPreset);
        writeSavedPresetParams(currentPreset, parameterValues || {});
      } catch (e) {
        console.warn('localStorage write failed', e);
      }
    }, 150);
    return () => { if (saveTimer.current) clearTimeout(saveTimer.current); };
  }, [currentPreset, parameterValues]);

  const selectPreset = async (presetName: string) => {
    const preset = presets.find(p => p.name === presetName);
    if (!preset) return;

    const savedMap = readSavedPresetParamsMap();
    const resolvedValues = mergePresetParams(preset, savedMap[presetName]);

    setParameterValues(resolvedValues);
    setCurrentPreset(presetName);

    if (typeof window !== 'undefined') {
      try {
        localStorage.setItem(LS_PRESET_KEY, presetName);
        writeSavedPresetParams(presetName, resolvedValues);
      } catch (e) {
        console.warn('localStorage write failed', e);
      }
    }

    const payload = buildPresetPayload(preset, resolvedValues);
    try {
      await invoke('set_preset', { presetName, parameters: payload });
    } catch (error) {
      console.error(error);
    }
  };

  const resetPresetToDefault = async () => {
    const preset = presets.find(p => p.name === currentPreset);
    if (!preset) return;

    const defaults = getDefaultParamsForPreset(preset);
    setParameterValues(defaults);
    writeSavedPresetParams(preset.name, defaults);

    const payload = buildPresetPayload(preset, defaults);
    try {
      await invoke('set_preset', { presetName: preset.name, parameters: payload });
    } catch (error) {
      console.error('Failed to reset preset to default:', error);
    }
  };

  const updateParameter = async (paramName: string, value: any) => {
    const newValues = { ...parameterValues, [paramName]: value };
    setParameterValues(newValues);
    let paramValue: ParameterValue;
    if (typeof value === 'number') paramValue = { type: 'Float', value };
    else if (typeof value === 'object' && 'r' in value) paramValue = { type: 'Color', value };
    else return;
    try { await invoke('adjust_preset_parameter', { presetName: currentPreset, paramName, value: paramValue }); } catch (error) { console.error(error); }
  };

  const calculatePercentage = (val: number, min: number, max: number) => {
    if (max <= min) return 0;
    const percent = ((val - min) / (max - min)) * 100;
    return Math.round(percent);
  };

  const renderParameterControl = (param: ParameterConfig) => {
    const currentValue = parameterValues[param.name] ?? param.default;

    if (param.param_type.type === 'Float') {
      const percent = calculatePercentage(currentValue, param.min, param.max);
      return (
        <div key={param.name} className="py-5 border-b border-zinc-900 group">
          <div className="flex justify-between items-baseline mb-4">
            <label className="text-[10px] font-bold text-zinc-500 uppercase tracking-[0.2em] group-hover:text-zinc-300 transition-colors">
              {param.label}
            </label>
            <span className="text-[10px] font-mono text-zinc-600 group-hover:text-white transition-colors tracking-tighter">
              {param.min === param.max ? 'FIXED' : `${percent}%`}
            </span>
          </div>
          <div className="relative flex items-center h-2">
            <div className="absolute w-full h-px bg-zinc-800" />
            <div className="absolute h-[1.5px] bg-white transition-all duration-75" style={{ width: `${percent}%` }} />
            <input
              type="range"
              min={param.min}
              max={param.max}
              step={param.step}
              value={currentValue}
              onChange={(e) => updateParameter(param.name, parseFloat(e.target.value))}
              className="absolute w-full h-full opacity-0 cursor-crosshair z-10"
            />
          </div>
        </div>
      );
    } else if (param.param_type.type === 'Color') {
      const colorValue = isValidRgbColor(currentValue)
        ? `#${currentValue.r.toString(16).padStart(2, '0')}${currentValue.g.toString(16).padStart(2, '0')}${currentValue.b.toString(16).padStart(2, '0')}`
        : '#ffffff';
      return (
        <div key={param.name} className="flex items-center justify-between py-5 border-b border-zinc-900 group">
          <label className="text-[10px] font-bold text-zinc-500 uppercase tracking-[0.2em] group-hover:text-zinc-300 transition-colors">{param.label}</label>
          <div className="flex items-center gap-3">
            <span className="text-[9px] font-mono text-zinc-700 uppercase">{colorValue}</span>
            <input
              type="color"
              value={colorValue}
              onChange={(e) => {
                const hex = e.target.value;
                const r = parseInt(hex.slice(1, 3), 16), g = parseInt(hex.slice(3, 5), 16), b = parseInt(hex.slice(5, 7), 16);
                updateParameter(param.name, { r, g, b });
              }}
              className="w-4 h-4 bg-transparent border-none cursor-pointer"
            />
          </div>
        </div>
      );
    }
    return null;
  };

  if (loading) return (
    <div className="h-screen w-screen flex items-center justify-center bg-[#09090b]">
      <div className="w-4 h-4 border border-zinc-800 border-t-zinc-400 animate-spin rounded-full" />
    </div>
  );

  const currentPresetData = presets.find(p => p.name === currentPreset);

  return (
    <div className="flex flex-col md:flex-row h-screen bg-[#09090b] text-zinc-400 font-sans">

      {/* LEFT: SELECTOR (SIDEBAR) */}
      <div className="w-full md:w-64 border-b md:border-b-0 md:border-r border-zinc-900 p-6 md:p-8 flex flex-col min-h-0">
        <div className="flex items-center gap-2 mb-6 shrink-0">
          <div className="w-1.5 h-1.5 bg-zinc-600 rounded-full" />
          <h1 className="text-[10px] font-black uppercase tracking-[0.4em] text-zinc-600">Effects</h1>
        </div>

        <label className="text-[9px] text-zinc-700 uppercase font-bold tracking-widest mb-3 shrink-0">Library</label>

        <div
          role="listbox"
          aria-label="Lighting Presets"
          className="flex-1 overflow-y-auto min-h-0 max-h-48 md:max-h-none space-y-1 pr-1"
        >
          {presets.map((p) => {
            const isActive = p.name === currentPreset;
            return (
              <button
                key={p.name}
                type="button"
                role="option"
                aria-selected={isActive}
                onClick={() => selectPreset(p.name)}
                className={`w-full text-left px-3 py-2.5 text-xs tracking-wide transition-colors border-l-2 ${
                  isActive
                    ? 'border-white bg-zinc-900/80 text-white font-medium'
                    : 'border-transparent text-zinc-500 hover:text-zinc-200 hover:bg-zinc-900/40'
                }`}
              >
                {p.display_name}
              </button>
            );
          })}
        </div>

        <div className="mt-6 pt-4 shrink-0">
          <div className="h-px w-full bg-zinc-900" />
          <p className="text-[8px] uppercase tracking-widest text-zinc-800 mt-4 font-mono">Status: Connected</p>
        </div>
      </div>

      {/* RIGHT: ADJUSTMENTS (WORKSPACE) */}
      <div className="flex-1 overflow-y-auto px-10 md:px-20 py-16">
        <div className="max-w-2xl">
          {currentPresetData ? (
            <div className="space-y-14">
              <header className="flex flex-col sm:flex-row sm:items-start sm:justify-between gap-4">
                <div className="space-y-2">
                  <h2 className="text-3xl font-light tracking-tight text-zinc-100 italic">{currentPresetData.display_name}</h2>
                  <p className="text-[11px] text-zinc-600 uppercase tracking-widest font-medium">{currentPresetData.description}</p>
                </div>

                <button
                  type="button"
                  onClick={resetPresetToDefault}
                  className="inline-flex items-center gap-2 self-start px-3.5 py-2 border border-zinc-800 text-[10px] font-bold uppercase tracking-[0.2em] text-zinc-400 hover:text-white hover:border-zinc-500 transition-colors shrink-0"
                >
                  <RotateCcw size={12} />
                  Reset to Default
                </button>
              </header>

              <div className="space-y-4">
                {currentPresetData.parameters.map(renderParameterControl)}
              </div>
            </div>
          ) : (
            <div className="h-full flex items-center justify-center opacity-10 select-none">
              <h1 className="text-8xl font-black tracking-tighter uppercase italic">Offline</h1>
            </div>
          )}
        </div>
      </div>

    </div>
  );
}
