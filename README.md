# PapaShop

Editor de imágenes ultra simple para **Windows 11**, escrito en Rust y pensado especialmente para usuarios mayores que solo necesitan las herramientas esenciales sin la complejidad de Photoshop.

## Funciones incluidas

- **Recortar (Crop)**: Marco interactivo con manijas grandes, regla de tercios, proporciones rápidas (Libre, 1:1, 4:3, 16:9) y doble clic sobre la imagen (o `Enter`) para aplicar.
- **Cambiar tamaño (Resize)**: Ancho y alto en píxeles con *Mantener proporción* activado por defecto y atajos de 1 clic (50%, 75%, WhatsApp/Mail 1280 px, Full HD 1920 px).
- **Tono automático (tono y color)**: Mejora exposición, contraste y balance de color en un solo clic.
- **Brillo y Contraste**: Vista previa en tiempo real, botones `-`/`+` para ajuste fino y botón *Mantener para ver original*.
- **Rotar**: Giro sin pérdida de 90° a la derecha, 90° a la izquierda y 180° (dar vuelta) en un solo clic.
- **Quitar fondo (IA local offline)**: Detecta el objeto principal con RMBG-1.4 (cuantizado) y reemplaza el fondo por **blanco puro** o **transparente**, con ajuste fino de borde y recorte centrado opcional.
- **Marca de agua (PNG)**: Coloca un logo PNG en cualquiera de las 4 esquinas o el centro, con control de opacidad y tamaño, vista previa en vivo y memoria del último logo elegido.
- **Pestañas múltiples**: Con asterisco naranja (`*`) cuando hay cambios sin guardar, botón de cierre (`X`) con confirmación y navegación rápida con `Ctrl+Tab` y `Shift+Ctrl+Tab`.
- **Zoom y movimiento estilo Photoshop**: Rueda del mouse para zoom al cursor, arrastrar directo (o `Espacio + arrastrar` / clic central) para mover, y botón **Ajustar** en la barra inferior.
- **Deshacer / Rehacer** (`Ctrl+Z` / `Ctrl+Y`) hasta 20 pasos por imagen.
- **Formatos soportados**: `JPG`, `PNG` (con transparencia), `WEBP` (con transparencia) y `BMP`. Al usar **Guardar como**, sugiere `JPG` por defecto con un diálogo simple de calidad y tamaño estimado.

## Compilación y ejecución

```powershell
# Ejecutar pruebas unitarias
cargo test

# Compilar ejecutable optimizado para Windows 11
cargo build --release
```

El ejecutable final queda en:
`target\release\papashop.exe`
