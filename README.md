# PapaShop

Editor de imágenes ultra simple para **Windows 11**, escrito en Rust y pensado especialmente para usuarios mayores que solo necesitan las herramientas esenciales sin la complejidad de Photoshop.

## Funciones incluidas

- **Recortar (Crop)**: Marco interactivo con manijas grandes, regla de tercios, proporciones rápidas (Libre, 1:1, 4:3, 16:9) y doble clic sobre la imagen (o `Enter`) para aplicar.
- **Cambiar tamaño (Resize)**: Ancho y alto en píxeles con *Mantener proporción* activado por defecto y atajos de 1 clic (`50%`, `75%`, WhatsApp/Mail `1280 px`, Full HD `1920 px`).
- **Tono automático (tono y color)**: Mejora exposición, contraste y balance de color en un solo clic.
- **Brillo y Contraste**: Vista previa en tiempo real, botones `-`/`+` para ajuste fino y botón *Mantener para ver original*.
- **Rotar**: Giro sin pérdida de 90° a la derecha, 90° a la izquierda y 180° (dar vuelta) en un solo clic.
- **Quitar fondo (IA local offline)**: Detecta el objeto principal en CPU con **RMBG-1.4** (cuantizado) y reemplaza el fondo por **blanco puro** o **transparente**, con ajuste fino de borde y recorte centrado opcional. *(Opcional: requiere los dos archivos de IA detallados abajo.)*
- **Marca de agua (PNG)**: Coloca un logo PNG en cualquiera de las 4 esquinas o el centro, con control de opacidad y tamaño, vista previa en vivo y memoria del último logo elegido.
- **Pestañas múltiples**: Con asterisco naranja (`*`) cuando hay cambios sin guardar, botón de cierre (`X`) con confirmación y navegación rápida con `Ctrl+Tab` y `Shift+Ctrl+Tab`.
- **Zoom y movimiento estilo Photoshop**: Rueda del mouse para zoom al cursor, arrastrar directo (o `Espacio + arrastrar` / clic central) para mover, y botón **Ajustar** en la barra inferior.
- **Deshacer / Rehacer** (`Ctrl+Z` / `Ctrl+Y`) hasta 20 pasos por imagen.
- **Formatos soportados**: `JPG`, `PNG` (con transparencia), `WEBP` (con transparencia) y `BMP`. Al usar **Guardar como**, sugiere `JPG` por defecto con un diálogo simple de calidad y tamaño estimado.

---

## Requisitos para compilar (Windows 11)

- **Rust** (toolchain `x86_64-pc-windows-msvc`)
- **Visual Studio Build Tools** (C++ / MSVC) + **Windows 10/11 SDK** (incluye `rc.exe` para embeber el ícono y metadatos en el `.exe`).

---

## Compilación

```powershell
# Ejecutar pruebas unitarias
cargo test

# Compilar ejecutable optimizado y autocontenido (CRT estático)
cargo build --release
```

El ejecutable final queda en `target\release\papashop.exe`.

> **Nota:** `papashop.exe` funciona de forma independiente para todas las herramientas **excepto** *Quitar fondo*. Para habilitar *Quitar fondo* offline, descargá los dos archivos de IA indicados a continuación.

---

## Configuración de «Quitar fondo» (descarga de DLL y modelo IA)

Para mantener el repositorio liviano y respetar las licencias de terceros, la biblioteca de inferencia (`onnxruntime.dll`) y el modelo ONNX (`rmbg-1.4.onnx`) no se incluyen en Git.

### Estructura de carpeta portable

Colocá los archivos junto a `papashop.exe` (o dentro de `ai_runtime\` en la raíz del proyecto durante desarrollo):

```text
PapaShop\
├── papashop.exe
├── onnxruntime.dll
└── models\
    └── rmbg-1.4.onnx
```

### Descarga manual (enlaces oficiales)

1. **ONNX Runtime (`onnxruntime.dll`, ~11 MB — Microsoft, licencia MIT)**
   - Descargar el ZIP `onnxruntime-win-x64-1.20.1.zip` (o compatible v1.17–v1.24) desde:
     https://github.com/microsoft/onnxruntime/releases/tag/v1.20.1
   - Extraer `lib\onnxruntime.dll` y copiarlo junto a `papashop.exe`.

2. **Modelo RMBG-1.4 cuantizado (`rmbg-1.4.onnx`, ~42 MB — BRIA AI)**
   - Descargar `onnx/model_quantized.onnx` desde Hugging Face:
     https://huggingface.co/briaai/RMBG-1.4/resolve/main/onnx/model_quantized.onnx
   - Guardarlo como `models\rmbg-1.4.onnx` junto a `papashop.exe`.

### Descarga rápida desde PowerShell (Windows 11)

Ejecutá estos comandos en la raíz del repositorio para preparar `ai_runtime\` (desarrollo) o reemplazá `ai_runtime` por la carpeta donde tengas `papashop.exe`:

```powershell
New-Item -ItemType Directory -Force -Path ai_runtime\models | Out-Null

# 1. Descargar ONNX Runtime v1.20.1 (Windows x64) y extraer onnxruntime.dll
curl.exe -L --fail -o ai_runtime\ort.zip "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-win-x64-1.20.1.zip"
Expand-Archive -Force -Path ai_runtime\ort.zip -DestinationPath ai_runtime\ort_tmp
Copy-Item -Force ai_runtime\ort_tmp\onnxruntime-win-x64-1.20.1\lib\onnxruntime.dll ai_runtime\onnxruntime.dll
Remove-Item -Recurse -Force ai_runtime\ort_tmp, ai_runtime\ort.zip

# 2. Descargar modelo RMBG-1.4 cuantizado (~42 MB)
curl.exe -L --fail -o ai_runtime\models\rmbg-1.4.onnx "https://huggingface.co/briaai/RMBG-1.4/resolve/main/onnx/model_quantized.onnx"
```

---

## Atajos de teclado

| Atajo | Acción |
| :--- | :--- |
| `Ctrl+O` | Abrir una o más imágenes |
| `Ctrl+S` | Guardar |
| `Ctrl+Shift+S` | Guardar como... |
| `Ctrl+Z` / `Ctrl+Y` | Deshacer / Rehacer |
| `Ctrl+Tab` / `Shift+Ctrl+Tab` | Pasar a la pestaña siguiente / anterior |
| `Rueda del mouse` | Zoom centrado en el cursor |
| `Arrastrar` o `Espacio + arrastrar` | Mover la imagen |
| `Ctrl+0` / `Ctrl+1` | Ajustar a pantalla / Ver al 100% |
| `Doble clic` o `Enter` (en Recortar) | Aplicar recorte |
| `Esc` | Cancelar herramienta activa |

---

## Licencias de componentes externos de IA

- **ONNX Runtime** (`onnxruntime.dll`): Copyright Microsoft Corporation — Licencia **MIT**.
- **BRIA RMBG-1.4** (`model_quantized.onnx`): Copyright BRIA AI — Licencia **Creative Commons Attribution-NonCommercial 4.0 (CC BY-NC 4.0)** *(uso personal/no comercial; para distribución comercial puede reemplazarse por un modelo ONNX de segmentación con licencia permisiva compatible)*.
