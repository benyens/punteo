// Interfaz en C para BSRoformer.cpp. Ninguna excepción cruza hacia Rust.
#include <algorithm>
#include <cstddef>
#include <cstdio>
#include <exception>
#include <vector>

#include <bs_roformer/inference.h>

extern "C" {

enum { SEPARADOR_LISTO = 0, SEPARADOR_CANCELADO = 1, SEPARADOR_ERROR = 2 };

// `entrada`: estéreo intercalado, 2 * cuadros valores. `salida`: pistas * 2 * cuadros valores.
// `avance` recibe de 0 a 1 y `cancelar` responde si hay que parar; se llaman desde otros hilos.
int separador_separar(const char *modelo, const float *entrada, size_t cuadros, float *salida, int pistas,
                      void *contexto, void (*avance)(void *, float), bool (*cancelar)(void *), char *error,
                      size_t largo_error) {
    try {
        Inference motor(modelo);
        if (motor.GetNumStems() != pistas) {
            std::snprintf(error, largo_error, "el modelo entrega %d pistas y se esperaban %d", motor.GetNumStems(), pistas);
            return SEPARADOR_ERROR;
        }
        std::vector<float> audio(entrada, entrada + 2 * cuadros);
        auto resultado = motor.Process(
            audio, motor.GetDefaultChunkSize(), motor.GetDefaultNumOverlap(),
            [&](float parte) { avance(contexto, parte); }, [&] { return cancelar(contexto); });
        for (int p = 0; p < pistas; ++p) {
            std::copy_n(resultado.at(p).begin(), std::min(resultado[p].size(), 2 * cuadros), salida + p * 2 * cuadros);
        }
        return SEPARADOR_LISTO;
    } catch (const std::exception &e) {
        if (cancelar(contexto)) {
            return SEPARADOR_CANCELADO;
        }
        std::snprintf(error, largo_error, "%s", e.what());
        return SEPARADOR_ERROR;
    }
}
}
